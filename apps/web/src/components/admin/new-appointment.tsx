"use client";
import { Button, Card, Input, Label, Sheet, SheetBody, SheetContent, SheetDescription, SheetHeader, SheetTitle, VisuallyHidden } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import { type FormEvent, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { today } from "@/lib/admin";
import { api, errorCode } from "@/lib/api";
import { createIntentKeys, MAX_SERVICES } from "@/lib/booking";
import type { Client } from "@/lib/clients";
import type { CreateAppointment, Page, Professional, Service } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { ProfessionalStep, ServicesStep } from "../booking/steps";
import { AppointmentSummary } from "../booking/summary";
import { Alert, Loading, LoadError } from "../ui";
import { ActionResult } from "./common";
import { useAdmin } from "./shell";
import { SlotPicker, useAvailability } from "./slot-picker";

function ClientPicker({ selected, onSelect }: { selected: Client | null; onSelect: (client: Client) => void }) {
  const { base } = useAdmin();
  const [search, setSearch] = useState("");
  const results = useResource(search ? `client-search:${search}` : null, () =>
    api.get<Page<Client>>(`${base}/clients`, { query: { q: search, limit: 10 } }),
  );
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSearch(String(new FormData(event.currentTarget).get("q") ?? "").trim());
  }
  return (
    <Stack space="2">
      <form onSubmit={submit} className="app-row" style={{ alignItems: "end" }} role="search">
        <div className="app-field" style={{ flex: 1 }}>
          <Label htmlFor="client-q">{a.agenda.clientSearch}</Label>
          <Input id="client-q" name="q" autoComplete="off" />
        </div>
        <Button type="submit" variant="outline">{a.search}</Button>
      </form>
      {selected && <p>{a.agenda.client}: <strong>{selected.displayName}</strong></p>}
      {search && results.status === "loading" && <Loading />}
      {results.status === "error" && <LoadError error={results.error} onRetry={results.reload} />}
      {results.status === "ready" && results.data.items.length === 0 && <Alert>{a.agenda.noClients}</Alert>}
      {results.status === "ready" && results.data.items.length > 0 && (
        <fieldset className="app-fieldset">
          <legend className="neshel-visually-hidden">{a.agenda.chooseClient}</legend>
          <div className="app-list">
            {results.data.items.map((c) => (
              <label key={c.id} className="app-choice">
                <input type="radio" name="client" checked={selected?.id === c.id} onChange={() => onSelect(c)} />
                <span>
                  <strong>{c.displayName}</strong>
                  <span className="app-caption" style={{ display: "block" }}>{[c.email, c.whatsappPhone].filter(Boolean).join(" · ")}</span>
                </span>
              </label>
            ))}
          </div>
        </fieldset>
      )}
    </Stack>
  );
}

function Form({ date: initialDate, onCreated }: { date: string; onCreated: (id: string) => void }) {
  const { slug } = useApp();
  const { base, business } = useAdmin();
  const [client, setClient] = useState<Client | null>(null);
  const [serviceIds, setServiceIds] = useState<string[]>([]);
  const [professionalId, setProfessionalId] = useState<string | null>(null);
  const min = today(business.timezone);
  const [date, setDate] = useState(initialDate > min ? initialDate : min);
  const [startAt, setStartAt] = useState<string | null>(null);
  const [keys] = useState(() => createIntentKeys());
  const action = useAction();
  const joined = serviceIds.join(",");

  const services = useResource(`services:${slug}`, () => api.get<Service[]>(`/b/${slug}/public/services`));
  const professionals = useResource(joined ? `admin-pros:${joined}` : null, () =>
    api.get<Professional[]>(`/b/${slug}/public/professionals`, { query: { serviceIds: joined } }),
  );
  const professional = professionals.data?.find((p) => p.id === professionalId);
  const availability = useAvailability(joined, professional?.id ?? "", date);
  const slot = availability.data?.slots.find((s) => s.startAt === startAt);

  function toggle(id: string) {
    setServiceIds((ids) => (ids.includes(id) ? ids.filter((i) => i !== id) : ids.length < MAX_SERVICES ? [...ids, id] : ids));
    setProfessionalId(null);
    setStartAt(null);
  }

  async function submit() {
    if (!client || !professional || !slot || !availability.data) return;
    const body: CreateAppointment = {
      clientId: client.id, serviceIds, professionalId: professional.id, startAt: slot.startAt,
      quoteFingerprint: availability.data.quoteFingerprint,
    };
    let code = "";
    let created = "";
    const ok = await action.run(async () => {
      try {
        created = (await api.post<{ id: string }>(`${base}/appointments`, { body, idempotencyKey: keys.keyFor(body) })).id;
      } catch (error) {
        code = errorCode(error);
        throw error;
      }
    });
    if (ok) return onCreated(created);
    if (code === "IDEMPOTENCY_CONFLICT") keys.reset();
    if (code === "SLOT_UNAVAILABLE" || code === "QUOTE_CHANGED") {
      setStartAt(null);
      availability.reload();
      professionals.reload();
    }
  }

  return (
    <Stack space="4">
      <ClientPicker selected={client} onSelect={setClient} />
      <Heading as="h3" size="lg">{a.agenda.chooseServices}</Heading>
      {services.status === "loading" && <Loading />}
      {services.status === "error" && <LoadError error={services.error} onRetry={services.reload} />}
      {services.status === "ready" && services.data.length === 0 && <Alert>{t.home.noServices}</Alert>}
      {services.status === "ready" && <ServicesStep services={services.data} selected={serviceIds} onToggle={toggle} />}
      <Heading as="h3" size="lg">{a.agenda.chooseProfessional}</Heading>
      {serviceIds.length === 0 && <p className="app-caption">{a.agenda.needServices}</p>}
      {joined && professionals.status === "loading" && <Loading />}
      {professionals.status === "error" && <LoadError error={professionals.error} onRetry={professionals.reload} />}
      {professionals.status === "ready" && professionals.data.length === 0 && <Alert>{t.booking.noProfessional}</Alert>}
      {professionals.status === "ready" && (
        <ProfessionalStep professionals={professionals.data} selected={professionalId} onSelect={(id) => { setProfessionalId(id); setStartAt(null); }} />
      )}
      {professional && (
        <>
          <Heading as="h3" size="lg">{a.agenda.chooseSlot}</Heading>
          <SlotPicker availability={availability} date={date} selected={startAt} onSelect={setStartAt}
            onDate={(value) => { setDate(value); setStartAt(null); }} />
        </>
      )}
      {professional && slot && availability.data && (
        <Card>
          <Heading as="h3" size="lg">{a.agenda.summary}</Heading>
          <AppointmentSummary data={{
            professionalName: professional.displayName, items: availability.data.items, startAt: slot.startAt,
            serviceEndAt: slot.serviceEndAt, totalServiceMinutes: availability.data.totalServiceMinutes,
            bufferMinutes: availability.data.bufferMinutes, timezone: availability.data.timezone,
            totalPriceMinor: availability.data.totalPriceMinor, currency: availability.data.currency,
          }} />
        </Card>
      )}
      <ActionResult state={action} />
      {(!client || !slot) && <p className="app-caption">{!client ? a.agenda.chooseClient : a.agenda.needProfessionalSlot}</p>}
      <Button disabled={!client || !slot} loading={action.pending} onClick={submit}>{a.agenda.confirm}</Button>
    </Stack>
  );
}

export function NewAppointment({ open, date, onClose, onCreated }: { open: boolean; date: string; onClose: () => void; onCreated: (id: string) => void }) {
  return (
    <Sheet open={open} onOpenChange={(next) => !next && onClose()}>
      <SheetContent size="lg" closeLabel={a.close}>
        <SheetHeader>
          <SheetTitle>{a.agenda.newTitle}</SheetTitle>
          <VisuallyHidden asChild><SheetDescription>{a.agenda.newTitle}</SheetDescription></VisuallyHidden>
        </SheetHeader>
        <SheetBody>{open && <Form date={date} onCreated={onCreated} />}</SheetBody>
      </SheetContent>
    </Sheet>
  );
}
