"use client";
import { Badge, Button, Sheet, SheetBody, SheetContent, SheetDescription, SheetHeader, SheetTitle, VisuallyHidden } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import Link from "next/link";
import { useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { today } from "@/lib/admin";
import { api, errorCode } from "@/lib/api";
import { createIntentKeys } from "@/lib/booking";
import { formatDateTime, formatMoney, formatTime, localDate } from "@/lib/format";
import type { AdminAppointment, CancelReason, CancelRequest, OutcomeRequest, Professional, RescheduleRequest } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { Loading, LoadError } from "../ui";
import { ActionResult, ConfirmButton, SelectField, TextArea } from "./common";
import { useAdmin } from "./shell";
import { SlotPicker, useAvailability } from "./slot-picker";

/** Failures after which the shown appointment or slots are outdated. */
const STALE = ["VERSION_CONFLICT", "INVALID_TRANSITION", "SLOT_UNAVAILABLE", "QUOTE_CHANGED"];

function Reschedule({ data, run, pending }: {
  data: AdminAppointment;
  run: (body: RescheduleRequest) => Promise<boolean>;
  pending: boolean;
}) {
  const { slug } = useApp();
  const { business } = useAdmin();
  const serviceIds = data.items.map((i) => i.serviceId).join(",");
  const [professionalId, setProfessionalId] = useState(data.professional.id);
  const current = localDate(new Date(data.startAt), data.timezone);
  const min = today(business.timezone);
  const [date, setDate] = useState(current > min ? current : min);
  const [startAt, setStartAt] = useState<string | null>(null);
  const professionals = useResource(`admin-pros:${serviceIds}`, () =>
    api.get<Professional[]>(`/b/${slug}/public/professionals`, { query: { serviceIds } }),
  );
  // Staff may keep the current professional even after their public profile is withdrawn.
  const unpublished = professionals.data && !professionals.data.some((p) => p.id === data.professional.id) ? data.professional : null;
  const eligible = unpublished?.id === professionalId || professionals.data?.some((p) => p.id === professionalId);
  const availability = useAvailability(serviceIds, eligible ? professionalId : "", date, data.id);
  const slot = availability.data?.slots.find((s) => s.startAt === startAt);

  async function submit() {
    if (!slot || !availability.data) return;
    const ok = await run({ professionalId, startAt: slot.startAt, quoteFingerprint: availability.data.quoteFingerprint, expectedVersion: data.version });
    if (!ok) {
      setStartAt(null);
      availability.reload();
    }
  }

  if (professionals.status === "loading") return <Loading />;
  if (professionals.status === "error") return <LoadError error={professionals.error} onRetry={professionals.reload} />;
  return (
    <Stack space="3">
      <SelectField id="reschedule-pro" label={a.agenda.professional} value={eligible ? professionalId : ""}
        onChange={(e) => { setProfessionalId(e.target.value); setStartAt(null); }}
        options={[
          ...(eligible ? [] : [{ value: "", label: t.booking.chooseProfessional }]),
          ...(unpublished ? [{ value: unpublished.id, label: unpublished.displayName }] : []),
          ...professionals.data.map((p) => ({ value: p.id, label: `${p.displayName} (${t.common.minutes(p.totalServiceMinutes)})` })),
        ]} />
      {eligible && (
        <SlotPicker availability={availability} date={date} selected={startAt} onSelect={setStartAt}
          onDate={(value) => { setDate(value); setStartAt(null); }} />
      )}
      <Button disabled={!slot} loading={pending} onClick={submit}>{a.agenda.rescheduleConfirm}</Button>
    </Stack>
  );
}

function Detail({ id, onChanged }: { id: string; onChanged: () => void }) {
  const { base, can } = useAdmin();
  const path = `${base}/appointments/${encodeURIComponent(id)}`;
  const appointment = useResource(`admin-appointment:${id}`, () => api.get<AdminAppointment>(path));
  const action = useAction();
  const [keys] = useState(() => createIntentKeys());
  const [rescheduling, setRescheduling] = useState(false);
  const [reason, setReason] = useState<CancelReason>("schedule_conflict");
  const [message, setMessage] = useState("");
  const [openedAt] = useState(() => Date.now());
  const [shown, setShown] = useState<AdminAppointment>();
  // Keep the previous detail while reloading so the action result stays on screen.
  if (appointment.status === "ready" && appointment.data !== shown) setShown(appointment.data);

  async function mutate(verb: "cancel" | "outcome" | "reschedule", body: CancelRequest | OutcomeRequest | RescheduleRequest, success: string) {
    let failure = "";
    const ok = await action.run(async () => {
      try {
        await api.post(`${path}/${verb}`, { body, idempotencyKey: keys.keyFor({ path, verb, body }) });
      } catch (error) {
        failure = errorCode(error);
        throw error;
      }
    }, success);
    if (failure === "IDEMPOTENCY_CONFLICT") keys.reset();
    if (ok || STALE.includes(failure)) {
      appointment.reload();
      onChanged();
    }
    if (ok) setRescheduling(false);
    return ok;
  }

  if (appointment.status === "error") return <LoadError error={appointment.error} onRetry={appointment.reload} />;
  const data = appointment.data ?? shown;
  if (!data) return <Loading />;
  const confirmed = data.status === "confirmed";
  const started = Date.parse(data.startAt) <= openedAt;
  return (
    <Stack space="4">
      <ActionResult state={action} />
      <div><Badge variant="outline">{t.appointments.status[data.status] ?? data.status}</Badge></div>
      <dl className="app-summary">
        <dt>{a.agenda.client}</dt>
        <dd>
          {data.client.displayName}
          {can("clients.read.all", "clients.read.assigned") && (
            <span style={{ display: "block" }}><Link href={`/admin/clientes/${data.client.id}`}>{a.agenda.viewClient}</Link></span>
          )}
        </dd>
        <dt>{a.agenda.professional}</dt>
        <dd>{data.professional.displayName}</dd>
        <dt>{t.booking.services}</dt>
        <dd>
          <ol style={{ margin: 0, paddingInlineStart: "1.25rem" }}>
            {data.items.map((i) => <li key={i.serviceId}>{i.serviceName} ({t.common.minutes(i.durationMinutes)})</li>)}
          </ol>
        </dd>
        <dt>{t.booking.start}</dt>
        <dd><time dateTime={data.startAt}>{formatDateTime(data.startAt, data.timezone)}</time></dd>
        <dt>{a.agenda.serviceEnd}</dt>
        <dd className="app-tnum"><time dateTime={data.serviceEndAt}>{formatTime(data.serviceEndAt, data.timezone)}</time></dd>
        <dt>{t.booking.total}</dt>
        <dd>{t.common.minutes(data.totalServiceMinutes)}</dd>
        {typeof data.totalPriceMinor === "number" && data.currency && (
          <>
            <dt>{t.booking.totalPrice}</dt>
            <dd>{formatMoney(data.totalPriceMinor, data.currency)}</dd>
          </>
        )}
      </dl>
      {data.status !== "cancelled" && (
        <p className="app-buffer app-buffer-note">{a.agenda.bufferUntil(formatTime(data.blockedUntilAt, data.timezone))}</p>
      )}
      <p className="app-caption">{t.booking.timezone(data.timezone)} {t.booking.reference}: {data.id}</p>

      {confirmed && (
        <div className="app-row">
          {can("appointments.write.all", "appointments.write.own") && (
            <>
              <Button variant="outline" aria-expanded={rescheduling} onClick={() => { action.clear(); setRescheduling((v) => !v); }}>{a.agenda.reschedule}</Button>
              <ConfirmButton variant="destructive" pending={action.pending} label={a.agenda.cancelAppointment} title={a.agenda.cancelTitle} description={a.agenda.cancelLead}
                onConfirm={() => mutate("cancel", { expectedVersion: data.version, reasonCategory: reason, customerVisibleReason: message.trim() || null }, a.agenda.cancelled)}>
                <SelectField id="cancel-reason" label={t.appointments.reason} value={reason} onChange={(e) => setReason(e.target.value as CancelReason)}
                  options={Object.entries(t.appointments.reasons).map(([value, label]) => ({ value, label }))} />
                <TextArea id="cancel-message" label={a.agenda.visibleReason} maxLength={500} value={message} onChange={(e) => setMessage(e.target.value)} />
              </ConfirmButton>
            </>
          )}
          {started && can("appointments.outcome.all", "appointments.outcome.own") && (["completed", "no_show"] as const).map((outcome) => (
            <ConfirmButton key={outcome} pending={action.pending} label={outcome === "completed" ? a.agenda.complete : a.agenda.noShow}
              title={a.agenda.outcomeTitle} description={a.agenda.outcomeLead}
              onConfirm={() => mutate("outcome", { expectedVersion: data.version, outcome }, a.agenda.completed)} />
          ))}
        </div>
      )}
      {confirmed && rescheduling && (
        <Reschedule key={data.version} data={data} pending={action.pending} run={(body) => mutate("reschedule", body, a.agenda.rescheduled)} />
      )}

      {data.events && data.events.length > 0 && (
        <>
          <Heading as="h3" size="lg">{a.agenda.history}</Heading>
          <ul className="app-list">
            {data.events.map((e) => (
              <li key={`${e.version}-${e.type}`} className="app-caption">
                {a.agenda.events[e.type.replace("appointment.", "")] ?? e.type} · <time dateTime={e.occurredAt}>{formatDateTime(e.occurredAt, data.timezone)}</time>
                {e.reason ? ` · ${e.reason}` : ""}
              </li>
            ))}
          </ul>
        </>
      )}
    </Stack>
  );
}

export function AppointmentSheet({ id, onClose, onChanged }: { id: string | null; onClose: () => void; onChanged: () => void }) {
  return (
    <Sheet open={id !== null} onOpenChange={(open) => !open && onClose()}>
      <SheetContent size="lg" closeLabel={a.close}>
        <SheetHeader>
          <SheetTitle>{a.agenda.detail}</SheetTitle>
          <VisuallyHidden asChild><SheetDescription>{a.agenda.detail}</SheetDescription></VisuallyHidden>
        </SheetHeader>
        <SheetBody>{id && <Detail key={id} id={id} onChanged={onChanged} />}</SheetBody>
      </SheetContent>
    </Sheet>
  );
}
