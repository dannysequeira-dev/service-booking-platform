"use client";
import { Badge, Button, Card, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import { useState, useSyncExternalStore } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { fetchAll, gridRange, minutesOfDay, startOfDay, today, weekOf } from "@/lib/admin";
import { api } from "@/lib/api";
import { addDays, formatTime, localDate } from "@/lib/format";
import type { AdminAppointment, AdminProfessional, Service } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { Alert, Loading, LoadError } from "../ui";
import { AppointmentSheet } from "./appointment-sheet";
import { SelectField } from "./common";
import { NewAppointment } from "./new-appointment";
import { AdminPage, useAdmin } from "./shell";

type View = "day" | "week" | "list";

const PX_PER_MINUTE = 1.6;
const WIDE = "(min-width: 1024px)";

function subscribeWide(change: () => void) {
  const query = window.matchMedia(WIDE);
  query.addEventListener("change", change);
  return () => query.removeEventListener("change", change);
}

const dayLabel = (date: string) =>
  new Intl.DateTimeFormat("es-CR", { timeZone: "UTC", weekday: "long", day: "numeric", month: "long" }).format(new Date(`${date}T00:00:00Z`));

const clockLabel = (minute: number) => `${String(Math.floor(minute / 60)).padStart(2, "0")}:00`;

const statusLabel = (status: string) => t.appointments.status[status] ?? status;

function describe(item: AdminAppointment): string {
  const until = item.status === "cancelled" ? "" : `. ${a.agenda.bufferUntil(formatTime(item.blockedUntilAt, item.timezone))}`;
  const services = item.items.map((i) => i.serviceName).join(", ");
  return `${formatTime(item.startAt, item.timezone)} a ${formatTime(item.serviceEndAt, item.timezone)}, ${item.client.displayName}, ${services}, ${item.professional.displayName}, ${statusLabel(item.status)}${until}`;
}

interface Column {
  key: string;
  label: string;
  date: string;
  items: AdminAppointment[];
}

/** Appointment block followed by its distinct protected buffer; both share one hit area. */
function TimeGrid({ columns, timezone, onOpen }: { columns: Column[]; timezone: string; onOpen: (id: string) => void }) {
  const blocks = columns.flatMap((c) =>
    c.items.map((i) => ({ from: minutesOfDay(i.startAt, c.date, timezone), to: minutesOfDay(i.blockedUntilAt, c.date, timezone) })),
  );
  const range = gridRange(blocks);
  const height = (range.to - range.from) * PX_PER_MINUTE;
  const hours = Array.from({ length: (range.to - range.from) / 60 }, (_, i) => range.from + i * 60);
  return (
    <div className="app-grid-scroll" role="region" aria-label={a.agenda.grid} tabIndex={0}>
      <div className="app-grid" style={{ gridTemplateColumns: `3.5rem repeat(${columns.length}, minmax(10rem, 1fr))` }}>
        <span />
        {columns.map((c) => <div key={c.key} className="app-grid-head">{c.label}</div>)}
        <div style={{ position: "relative", blockSize: height }} aria-hidden="true">
          {hours.map((h) => (
            <span key={h} className="app-caption app-tnum" style={{ position: "absolute", insetBlockStart: (h - range.from) * PX_PER_MINUTE }}>{clockLabel(h)}</span>
          ))}
        </div>
        {columns.map((c) => (
          <ul key={c.key} className="app-grid-column" style={{ blockSize: height }} aria-label={c.label}>
            {c.items.length === 0 && <li className="neshel-visually-hidden">{a.agenda.emptyDay}</li>}
            {c.items.map((i) => {
              const from = minutesOfDay(i.startAt, c.date, timezone);
              const end = minutesOfDay(i.serviceEndAt, c.date, timezone);
              const until = minutesOfDay(i.blockedUntilAt, c.date, timezone);
              return (
                <li key={i.id} style={{ position: "absolute", insetInline: 4, insetBlockStart: (from - range.from) * PX_PER_MINUTE }}>
                  <button type="button" className="app-block" onClick={() => onOpen(i.id)} aria-label={describe(i)}>
                    <span className="app-block-service" style={{ blockSize: Math.max(44, (end - from) * PX_PER_MINUTE) }}>
                      <strong className="app-tnum">{formatTime(i.startAt, timezone)}–{formatTime(i.serviceEndAt, timezone)}</strong>
                      <span>{i.client.displayName}{i.status !== "confirmed" && ` · ${statusLabel(i.status)}`}</span>
                      <span className="app-caption">{i.items.map((x) => x.serviceName).join(", ")}</span>
                    </span>
                    <span className="app-buffer" style={{ blockSize: (until - end) * PX_PER_MINUTE }}>
                      {a.agenda.bufferUntil(formatTime(i.blockedUntilAt, timezone))}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        ))}
      </div>
    </div>
  );
}

/** One row per appointment (never per service); the keyboard alternative to the grid. */
function AgendaList({ dates, items, timezone, onOpen }: { dates: string[]; items: AdminAppointment[]; timezone: string; onOpen: (id: string) => void }) {
  if (items.length === 0) return <Alert>{a.agenda.empty}</Alert>;
  return (
    <Stack space="4">
      {dates.map((date) => {
        const day = items.filter((i) => localDate(new Date(i.startAt), timezone) === date);
        if (day.length === 0) return null;
        return (
          <section key={date} aria-labelledby={`day-${date}`}>
            <Heading as="h2" size="xl" id={`day-${date}`}>{dayLabel(date)}</Heading>
            <ul className="app-list">
              {day.map((i) => (
                <Card as="li" key={i.id} padding="sm">
                  <div className="app-row app-row-between">
                    <strong className="app-tnum">
                      <time dateTime={i.startAt}>{formatTime(i.startAt, timezone)}</time>–<time dateTime={i.serviceEndAt}>{formatTime(i.serviceEndAt, timezone)}</time>
                    </strong>
                    <Badge variant="outline">{statusLabel(i.status)}</Badge>
                  </div>
                  <p className="app-secondary">{i.client.displayName} · {i.items.map((x) => x.serviceName).join(", ")} · {i.professional.displayName}</p>
                  {i.status !== "cancelled" && <p className="app-buffer app-buffer-note">{a.agenda.bufferUntil(formatTime(i.blockedUntilAt, timezone))}</p>}
                  <div><Button variant="outline" onClick={() => onOpen(i.id)} aria-label={`${a.agenda.detail}: ${describe(i)}`}>{a.agenda.detail}</Button></div>
                </Card>
              ))}
            </ul>
          </section>
        );
      })}
    </Stack>
  );
}

function Agenda({ appointmentId }: { appointmentId?: string }) {
  const { slug } = useApp();
  const { base, business, can } = useAdmin();
  const timezone = business.timezone;
  const wide = useSyncExternalStore(subscribeWide, () => window.matchMedia(WIDE).matches, () => true);
  const [chosen, setView] = useState<View | null>(null);
  const view = chosen ?? (wide ? "day" : "list");
  const [date, setDate] = useState(() => today(timezone));
  const [filters, setFilters] = useState({ professionalId: "", serviceId: "", status: "" });
  const [open, setOpen] = useState<string | null>(appointmentId ?? null);
  const [creating, setCreating] = useState(false);

  const dates = view === "day" ? [date] : weekOf(date);
  const professionals = useResource(can("catalog.read") ? "agenda-pros" : null, () => fetchAll<AdminProfessional>(`${base}/professionals`));
  const services = useResource(`services:${slug}`, () => api.get<Service[]>(`/b/${slug}/public/services`));
  const appointments = useResource(`agenda:${dates[0]}:${dates.length}:${JSON.stringify(filters)}`, () =>
    fetchAll<AdminAppointment>(`${base}/appointments`, {
      from: startOfDay(dates[0]!, timezone),
      to: startOfDay(addDays(dates[dates.length - 1]!, 1), timezone),
      ...filters,
    }),
  );

  const items = appointments.data ?? [];
  // Cancelled bookings released their time: they stay in the list, not on the grid.
  const live = items.filter((i) => i.status !== "cancelled");
  const known = new Map<string, string>([
    ...(professionals.data ?? []).filter((p) => p.active).map((p) => [p.id, p.publicDisplayName] as const),
    ...items.map((i) => [i.professional.id, i.professional.displayName] as const),
  ]);
  const weekProfessional = filters.professionalId || (known.size === 1 ? [...known.keys()][0]! : "");
  const columns: Column[] =
    view === "week"
      ? dates.map((d) => ({
          key: d, date: d, label: dayLabel(d),
          items: live.filter((i) => i.professional.id === weekProfessional && localDate(new Date(i.startAt), timezone) === d),
        }))
      : [...known]
          .filter(([id]) => !filters.professionalId || id === filters.professionalId)
          .map(([id, label]) => ({ key: id, label, date, items: live.filter((i) => i.professional.id === id) }));
  const step = view === "day" ? 1 : 7;
  const set = (name: keyof typeof filters) => (e: { target: { value: string } }) => setFilters((f) => ({ ...f, [name]: e.target.value }));
  const anyOption = { value: "", label: a.any };

  return (
    <>
      <div className="app-row" style={{ alignItems: "end" }}>
        <Button variant="outline" onClick={() => setDate(today(timezone))}>{a.agenda.today}</Button>
        <Button variant="outline" onClick={() => setDate(addDays(date, -step))}>{a.agenda.previous}</Button>
        <div className="app-field">
          <Label htmlFor="agenda-date">{a.date}</Label>
          <Input id="agenda-date" type="date" value={date} onChange={(e) => e.target.value && setDate(e.target.value)} />
        </div>
        <Button variant="outline" onClick={() => setDate(addDays(date, step))}>{a.agenda.next}</Button>
        <div className="app-row" role="group" aria-label={a.agenda.view}>
          {(["day", "week", "list"] as const).map((v) => (
            <Button key={v} variant={view === v ? "secondary" : "outline"} aria-pressed={view === v} onClick={() => setView(v)}>{a.agenda.views[v]}</Button>
          ))}
        </div>
        {can("appointments.write.all", "appointments.write.own") && <Button onClick={() => setCreating(true)}>{a.agenda.create}</Button>}
      </div>
      <div className="app-filters">
        <SelectField id="filter-pro" label={a.agenda.professional} value={filters.professionalId} onChange={set("professionalId")}
          options={[anyOption, ...[...known].map(([value, label]) => ({ value, label }))]} />
        <SelectField id="filter-service" label={a.agenda.service} value={filters.serviceId} onChange={set("serviceId")}
          options={[anyOption, ...(services.data ?? []).map((s) => ({ value: s.id, label: s.name }))]} />
        <SelectField id="filter-status" label={a.status} value={filters.status} onChange={set("status")}
          options={[anyOption, ...Object.entries(t.appointments.status).map(([value, label]) => ({ value, label }))]} />
      </div>
      <p className="app-caption" role="status">
        {view === "day" ? dayLabel(date) : `${dayLabel(dates[0]!)} – ${dayLabel(dates[dates.length - 1]!)}`}. {t.booking.timezone(timezone)}
      </p>
      {appointments.status === "loading" && <Loading />}
      {appointments.status === "error" && <LoadError error={appointments.error} onRetry={appointments.reload} />}
      {appointments.status === "ready" &&
        (view === "list" ? (
          <AgendaList dates={dates} items={items} timezone={timezone} onOpen={setOpen} />
        ) : view === "week" && !weekProfessional ? (
          <Alert>{a.agenda.needProfessional}</Alert>
        ) : columns.length === 0 ? (
          <Alert>{a.agenda.empty}</Alert>
        ) : (
          <TimeGrid columns={columns} timezone={timezone} onOpen={setOpen} />
        ))}
      <AppointmentSheet id={open} onClose={() => setOpen(null)} onChanged={appointments.reload} />
      <NewAppointment open={creating} date={date} onClose={() => setCreating(false)}
        onCreated={(id) => { setCreating(false); appointments.reload(); setOpen(id); }} />
    </>
  );
}

export function AgendaPage({ appointmentId }: { appointmentId?: string }) {
  return (
    <AdminPage title={a.agenda.title} any={["appointments.read.all", "appointments.read.own"]}>
      <Agenda appointmentId={appointmentId} />
    </AdminPage>
  );
}
