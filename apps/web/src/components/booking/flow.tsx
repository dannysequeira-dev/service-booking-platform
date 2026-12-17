"use client";
import { Button, Card } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import Link from "next/link";
import { type Ref, useEffect, useReducer, useRef, useState } from "react";
import { t } from "@/i18n/es-CR";
import { api, errorCode, errorMessage } from "@/lib/api";
import { clearDraft, createIntentKeys, type Draft, draftReducer, emptyDraft, loadDraft, saveDraft, STEPS, type Step } from "@/lib/booking";
import { addDays, localDate } from "@/lib/format";
import type { Appointment, Availability, Business, Professional, Service } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { Alert, Loading, LoadError } from "../ui";
import { ConfirmActions, type ConfirmFailureState } from "./confirm";
import { DateNavigator, ProfessionalStep, ServicesStep, SlotGrid } from "./steps";
import { AppointmentSummary } from "./summary";

const DEFAULT_TIMEZONE = "America/Costa_Rica";

/** `appointment` switches to rescheduling: the ordered service bundle is fixed. */
export function BookingFlow({ appointment }: { appointment?: Appointment }) {
  const { slug } = useApp();
  const base = `/b/${slug}`;
  const [draft, dispatch] = useReducer(draftReducer, undefined, (): Draft => {
    if (appointment) {
      return { ...emptyDraft, step: "professional", serviceIds: appointment.items.map((i) => i.serviceId) };
    }
    return loadDraft(window.sessionStorage) ?? emptyDraft;
  });
  const [notice, setNotice] = useState<string | null>(null);
  const [failure, setFailure] = useState<ConfirmFailureState>(null);
  const [pending, setPending] = useState(false);
  const [result, setResult] = useState<Appointment | null>(null);
  const [searching, setSearching] = useState(false);
  const [keys] = useState(() => createIntentKeys());
  const inFlight = useRef(false);
  const heading = useRef<HTMLElement>(null);
  const alert = useRef<HTMLDivElement>(null);
  const lastStep = useRef<Step>(draft.step);

  const business = useResource(`business:${slug}`, () => api.get<Business>(`${base}/public/business`));
  const timezone = business.data?.timezone ?? DEFAULT_TIMEZONE;
  const today = localDate(new Date(), timezone);
  const horizon = business.data?.policy?.horizonDays;
  const date = draft.date && draft.date >= today ? draft.date : today;
  const serviceIds = draft.serviceIds.join(",");

  const services = useResource(`services:${slug}`, () => api.get<Service[]>(`${base}/public/services`));
  const professionals = useResource(serviceIds ? `pros:${serviceIds}` : null, () =>
    api.get<Professional[]>(`${base}/public/professionals`, { query: { serviceIds } }),
  );
  const fetchSlots = (from: string, to: string) =>
    api.get<Availability>(`${base}/public/availability`, {
      query: { serviceIds, professionalId: draft.professionalId ?? "", fromLocalDate: from, toLocalDate: to },
    });
  const wantsSlots = draft.professionalId && (draft.step === "time" || draft.step === "confirm") && business.status !== "loading";
  const availability = useResource(wantsSlots ? `slots:${serviceIds}:${draft.professionalId}:${date}` : null, () => fetchSlots(date, date));

  const professional = professionals.data?.find((p) => p.id === draft.professionalId);
  const slot = availability.data?.slots.find((s) => s.startAt === draft.startAt);

  // A restored or refreshed selection can stop being valid: derive the step instead of trusting it.
  const professionalGone = draft.professionalId !== null && professionals.status === "ready" && !professional;
  const slotGone = draft.step === "confirm" && availability.status === "ready" && !slot;
  const step: Step = professionalGone && draft.step !== "services" ? "professional" : slotGone ? "time" : draft.step;
  const shownNotice = notice ?? (slotGone ? t.booking.draftStale : null);

  useEffect(() => {
    if (!appointment && !result) saveDraft(window.sessionStorage, draft);
  }, [draft, appointment, result]);

  useEffect(() => {
    if (lastStep.current === step) return;
    lastStep.current = step;
    (alert.current ?? heading.current)?.focus();
  }, [step]);

  useEffect(() => {
    if (notice) alert.current?.focus();
  }, [notice]);

  function go(next: Step) {
    setNotice(null);
    setFailure(null);
    dispatch({ type: "goto", step: next });
  }

  async function findNextDay() {
    setSearching(true);
    setNotice(null);
    try {
      // The API returns at most 31 days per query.
      const range = await fetchSlots(addDays(date, 1), addDays(date, 31));
      const next = range.slots[0];
      if (next) dispatch({ type: "date", date: localDate(new Date(next.startAt), range.timezone) });
      else setNotice(t.booking.noSlotsRange);
    } catch (error) {
      setNotice(errorMessage(error));
    } finally {
      setSearching(false);
    }
  }

  async function confirm(whatsappNoticeId: string | null) {
    if (inFlight.current || !slot || !availability.data || !draft.professionalId) return;
    inFlight.current = true;
    setPending(true);
    setFailure(null);
    const request = {
      professionalId: draft.professionalId,
      startAt: slot.startAt,
      quoteFingerprint: availability.data.quoteFingerprint,
    };
    const path = appointment ? `${base}/me/appointments/${appointment.id}/reschedule` : `${base}/me/appointments`;
    const body = appointment ? { ...request, expectedVersion: appointment.version } : { serviceIds: draft.serviceIds, ...request };
    try {
      if (whatsappNoticeId) {
        await api.put(`${base}/me/preferences/whatsapp`, { body: { granted: true, noticeDocumentId: whatsappNoticeId } });
      }
      const saved = await api.post<Appointment>(path, { body, idempotencyKey: keys.keyFor({ path, body }) });
      clearDraft(window.sessionStorage);
      setResult(saved);
    } catch (error) {
      const code = errorCode(error);
      if (code === "SLOT_UNAVAILABLE") {
        setNotice(errorMessage(error));
        dispatch({ type: "slotLost" });
        availability.reload();
      } else {
        setFailure({ code, message: errorMessage(error) });
        if (code === "QUOTE_CHANGED") {
          availability.reload();
          professionals.reload();
        }
        if (code === "IDEMPOTENCY_CONFLICT") keys.reset();
      }
    } finally {
      inFlight.current = false;
      setPending(false);
    }
  }

  if (result) {
    return (
      <Stack space="4" className="app-medium">
        <Heading as="h1" size="3xl">{appointment ? t.booking.rescheduled : t.booking.done}</Heading>
        <Card>
          <AppointmentSummary data={{ ...result, professionalName: result.professional.displayName }} />
          <p className="app-caption">{t.booking.reference}: {result.id}</p>
          {result.notifications?.map((n) => (
            <p key={n.channel} className="app-caption">
              {t.appointments.channel[n.channel] ?? n.channel}{n.channel === "whatsapp" && business.data?.whatsapp === "simulated" ? ` (${t.legal.simulated})` : ""}: {t.appointments.notificationStatus[n.status] ?? n.status}
            </p>
          ))}
        </Card>
        <Button asChild><Link href={`/cuenta/citas/${result.id}`}>{t.booking.viewAppointment}</Link></Button>
      </Stack>
    );
  }

  const visibleSteps = appointment ? STEPS.filter((s) => s !== "services") : STEPS;
  const titles: Record<Step, string> = {
    services: t.booking.chooseServices,
    professional: t.booking.chooseProfessional,
    time: t.booking.chooseTime,
    confirm: t.booking.review,
  };
  const quoteChanged = failure?.code === "QUOTE_CHANGED";

  return (
    <Stack space="6" className="app-medium">
      <p className="app-caption">{appointment ? t.booking.rescheduleTitle : t.booking.title}</p>
      <ol className="app-steps" aria-label={t.booking.stepsLabel}>
        {visibleSteps.map((s) => (
          <li key={s} aria-current={s === step ? "step" : undefined}>{t.booking.steps[s]}</li>
        ))}
      </ol>
      <Heading as="h1" size="2xl" ref={heading as Ref<HTMLElement>} tabIndex={-1}>{titles[step]}</Heading>
      {shownNotice && <Alert tone="warning" ref={alert}>{shownNotice}</Alert>}

      {step === "services" && (
        <>
          {services.status === "loading" && <Loading />}
          {services.status === "error" && <LoadError error={services.error} onRetry={services.reload} />}
          {services.status === "ready" && services.data.length === 0 && <Alert>{t.home.noServices}</Alert>}
          {services.status === "ready" && (
            <ServicesStep services={services.data} selected={draft.serviceIds} onToggle={(id) => dispatch({ type: "toggleService", id })} />
          )}
          <p className="app-caption">{t.home.estimate}</p>
          {draft.serviceIds.length === 0 && <p id="services-hint" className="app-caption">{t.booking.chooseOne} {t.booking.maxServices}</p>}
          <div>
            <Button disabled={draft.serviceIds.length === 0} aria-describedby={draft.serviceIds.length === 0 ? "services-hint" : undefined} onClick={() => go("professional")}>
              {t.common.continue}
            </Button>
          </div>
        </>
      )}

      {step === "professional" && (
        <>
          {professionals.status === "loading" && <Loading />}
          {professionals.status === "error" && <LoadError error={professionals.error} onRetry={professionals.reload} />}
          {professionals.status === "ready" && professionals.data.length === 0 && <Alert>{t.booking.noProfessional}</Alert>}
          {professionals.status === "ready" && (
            <ProfessionalStep professionals={professionals.data} selected={draft.professionalId} onSelect={(id) => dispatch({ type: "professional", id })} />
          )}
          <div className="app-row">
            {!appointment && <Button variant="outline" onClick={() => go("services")}>{t.common.back}</Button>}
            <Button disabled={!professional} onClick={() => go("time")}>{t.common.continue}</Button>
          </div>
        </>
      )}

      {step === "time" && (
        <>
          <DateNavigator date={date} min={today} max={horizon ? addDays(today, horizon) : undefined}
            onChange={(value) => { setNotice(null); dispatch({ type: "date", date: value }); }} />
          <p className="app-caption">{t.booking.timezone(availability.data?.timezone ?? timezone)}</p>
          {availability.status === "loading" && <Loading />}
          {availability.status === "error" && <LoadError error={availability.error} onRetry={availability.reload} />}
          {availability.status === "ready" && (
            <>
              <p className="app-secondary">
                {t.booking.total}: {t.common.minutes(availability.data.totalServiceMinutes)}. {t.booking.buffer(availability.data.bufferMinutes)}
              </p>
              <p role="status" className="app-caption">
                {availability.data.slots.length === 0 ? t.booking.noSlots : t.booking.slotsCount(availability.data.slots.length)}
              </p>
              {availability.data.slots.length === 0 ? (
                <div><Button variant="outline" loading={searching} onClick={findNextDay}>{t.booking.nextAvailable}</Button></div>
              ) : (
                <SlotGrid slots={availability.data.slots} timezone={availability.data.timezone} selected={draft.startAt}
                  onSelect={(startAt) => {
                    setNotice(null);
                    // Pin the shown day so a restored draft reloads the same slots.
                    dispatch({ type: "date", date });
                    dispatch({ type: "slot", startAt });
                  }} />
              )}
            </>
          )}
          <div className="app-row">
            <Button variant="outline" onClick={() => go("professional")}>{t.common.back}</Button>
            <Button disabled={!slot} onClick={() => go("confirm")}>{t.common.continue}</Button>
          </div>
        </>
      )}

      {step === "confirm" && (
        <>
          {quoteChanged && <Alert tone="warning">{`${failure.message} ${t.booking.updatedSummary}`}</Alert>}
          {(availability.status === "loading" || professionals.status === "loading") && <Loading />}
          {availability.status === "error" && <LoadError error={availability.error} onRetry={availability.reload} />}
          {professionals.status === "error" && <LoadError error={professionals.error} onRetry={professionals.reload} />}
          {availability.data && slot && professional && (
            <Card className={quoteChanged ? "app-changed" : undefined}>
              <AppointmentSummary data={{
                professionalName: professional.displayName,
                totalPriceMinor: availability.data.totalPriceMinor,
                currency: availability.data.currency,
                items: availability.data.items,
                startAt: slot.startAt,
                serviceEndAt: slot.serviceEndAt,
                totalServiceMinutes: availability.data.totalServiceMinutes,
                bufferMinutes: availability.data.bufferMinutes,
                timezone: availability.data.timezone,
              }} />
              <ConfirmActions business={business.data} reschedule={Boolean(appointment)} pending={pending} failure={failure}
                onConfirm={confirm} onLegalAccepted={() => setFailure(null)} />
            </Card>
          )}
          <div><Button variant="outline" onClick={() => go("time")}>{t.common.back}</Button></div>
        </>
      )}
    </Stack>
  );
}
