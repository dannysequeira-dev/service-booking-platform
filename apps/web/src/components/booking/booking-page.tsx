"use client";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { useSyncExternalStore } from "react";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import type { Appointment } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { RequireSession } from "../require-session";
import { Alert, Loading, LoadError } from "../ui";
import { BookingFlow } from "./flow";

const subscribe = () => () => {};

function Reschedule({ id }: { id: string }) {
  const { slug } = useApp();
  const appointment = useResource(`appointment:${id}`, () => api.get<Appointment>(`/b/${slug}/me/appointments/${encodeURIComponent(id)}`));
  if (appointment.status === "loading") return <Loading />;
  if (appointment.status === "error") return <LoadError error={appointment.error} onRetry={appointment.reload} />;
  if (appointment.data.status !== "confirmed") {
    return (
      <Stack space="4" className="app-medium">
        <Alert tone="warning">{t.booking.rescheduleBlocked}</Alert>
        <Link href="/cuenta/citas">{t.appointments.title}</Link>
      </Stack>
    );
  }
  return <BookingFlow appointment={appointment.data} />;
}

export function BookingPage({ rescheduleId }: { rescheduleId?: string }) {
  // The draft lives in sessionStorage, so the flow renders only in the browser.
  const inBrowser = useSyncExternalStore(subscribe, () => true, () => false);
  if (!inBrowser) return <Loading />;
  if (rescheduleId) return <RequireSession>{() => <Reschedule id={rescheduleId} />}</RequireSession>;
  return <BookingFlow />;
}
