"use client";
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle, AlertDialogTrigger, Button, Card, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { useState } from "react";
import { t } from "@/i18n/es-CR";
import { api, errorCode, errorMessage } from "@/lib/api";
import { createIntentKeys } from "@/lib/booking";
import type { Appointment } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { AppointmentSummary } from "../booking/summary";
import { RequireSession } from "../require-session";
import { Alert, Loading, LoadError, PageTitle } from "../ui";
import { StatusBadge } from "./appointments";

function Detail({ id }: { id: string }) {
  const { slug } = useApp();
  const path = `/b/${slug}/me/appointments/${encodeURIComponent(id)}`;
  const appointment = useResource(`appointment:${id}`, () => api.get<Appointment>(path));
  const [reason, setReason] = useState<string>("schedule_conflict");
  const [keys] = useState(() => createIntentKeys());
  const [state, setState] = useState<{ pending?: boolean; error?: string; done?: boolean }>({});

  async function cancel(version: number) {
    const body = { expectedVersion: version, reasonCategory: reason };
    setState({ pending: true });
    try {
      await api.post(`${path}/cancel`, { body, idempotencyKey: keys.keyFor({ path, body }) });
      setState({ done: true });
      appointment.reload();
    } catch (error) {
      setState({ error: errorCode(error) === "INVALID_TRANSITION" ? t.appointments.tooLate : errorMessage(error) });
      if (errorCode(error) === "VERSION_CONFLICT" || errorCode(error) === "INVALID_TRANSITION") appointment.reload();
    }
  }

  if (appointment.status === "loading") return <Loading />;
  if (appointment.status === "error") return <LoadError error={appointment.error} onRetry={appointment.reload} />;
  const data = appointment.data;
  return (
    <>
      {state.done && <Alert tone="success">{t.appointments.cancelled}</Alert>}
      {state.error && <Alert tone="danger">{state.error}</Alert>}
      <Card>
        <div><StatusBadge status={data.status} /></div>
        <AppointmentSummary data={{ ...data, professionalName: data.professional.displayName }} />
        <p className="app-caption">{t.booking.reference}: {data.id}</p>
      </Card>
      {data.status === "confirmed" && (
        <div className="app-row">
          <Button asChild variant="outline"><Link href={`/reservar?reprogramar=${data.id}`}>{t.appointments.reschedule}</Link></Button>
          <AlertDialog>
            <AlertDialogTrigger asChild>
              <Button variant="destructive" loading={state.pending}>{t.appointments.cancel}</Button>
            </AlertDialogTrigger>
            <AlertDialogContent>
              <AlertDialogHeader>
                <AlertDialogTitle>{t.appointments.cancelTitle}</AlertDialogTitle>
                <AlertDialogDescription>{t.appointments.cancelLead}</AlertDialogDescription>
              </AlertDialogHeader>
              <div className="app-field">
                <Label htmlFor="reason">{t.appointments.reason}</Label>
                <select id="reason" className="neshel-input" value={reason} onChange={(e) => setReason(e.target.value)}>
                  {Object.entries(t.appointments.reasons).map(([value, label]) => (
                    <option key={value} value={value}>{label}</option>
                  ))}
                </select>
              </div>
              <AlertDialogFooter>
                <AlertDialogCancel>{t.appointments.keep}</AlertDialogCancel>
                <AlertDialogAction variant="destructive" onClick={() => cancel(data.version)}>{t.appointments.cancel}</AlertDialogAction>
              </AlertDialogFooter>
            </AlertDialogContent>
          </AlertDialog>
        </div>
      )}
    </>
  );
}

export function AppointmentDetailPage({ id }: { id: string }) {
  return (
    <Stack space="4" className="app-medium">
      <PageTitle>{t.appointments.detail}</PageTitle>
      <RequireSession>{() => <Detail id={id} />}</RequireSession>
      <Link href="/cuenta/citas">{t.appointments.title}</Link>
    </Stack>
  );
}
