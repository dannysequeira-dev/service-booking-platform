"use client";
import { Button, Card, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import { type FormEvent, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { fetchAll } from "@/lib/admin";
import { api } from "@/lib/api";
import { validIntervals } from "@/lib/schedule";
import type { AdminProfessional, Closure, Interval, Schedule } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { useResource } from "@/lib/use-resource";
import { Alert, Loading, LoadError } from "../ui";
import { ActionResult, Check, ConfirmButton, PagedList, SelectField } from "./common";
import { AdminPage, useAdmin } from "./shell";

const DEFAULT_INTERVAL: Interval = { from: "09:00", to: "17:00" };

function Intervals({ prefix, day, value, disabled, onChange }: {
  prefix: string;
  day: string;
  value: Interval[];
  disabled: boolean;
  onChange: (value: Interval[]) => void;
}) {
  const set = (index: number, patch: Partial<Interval>) => onChange(value.map((x, i) => (i === index ? { ...x, ...patch } : x)));
  return (
    <>
      {value.map((interval, i) => (
        <div key={i} className="app-row" style={{ alignItems: "end" }}>
          {(["from", "to"] as const).map((edge) => (
            <div key={edge} className="app-field">
              <Label htmlFor={`${prefix}-${i}-${edge}`}>{a.schedules[edge](day, i + 1)}</Label>
              <Input id={`${prefix}-${i}-${edge}`} className="app-time" placeholder="HH:MM" maxLength={5} disabled={disabled}
                value={interval[edge]} onChange={(e) => set(i, { [edge]: e.target.value })} />
            </div>
          ))}
          {!disabled && (
            <Button type="button" variant="ghost" aria-label={`${a.remove}: ${day}, ${interval.from}`} onClick={() => onChange(value.filter((_, x) => x !== i))}>{a.remove}</Button>
          )}
        </div>
      ))}
    </>
  );
}

function WeeklyEditor({ schedule, editable, onSaved }: { schedule: Schedule; editable: boolean; onSaved: () => void }) {
  const { base } = useAdmin();
  const action = useAction();
  const [invalid, setInvalid] = useState(false);
  const stored = () => a.schedules.weekdays.map((_, i) => schedule.weekly.find((d) => d.weekday === i + 1)?.intervals ?? []);
  const [week, setWeek] = useState<Interval[][]>(stored);
  // A new server version replaces the draft without remounting, so the save message stays visible.
  const [version, setVersion] = useState(schedule.version);
  if (schedule.version !== version) {
    setVersion(schedule.version);
    setWeek(stored());
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const bad = !week.every(validIntervals);
    setInvalid(bad);
    if (bad) return;
    const days = week.map((intervals, i) => ({ weekday: i + 1, intervals })).filter((d) => d.intervals.length > 0);
    const ok = await action.run(
      () => api.put(`${base}/professionals/${schedule.professionalId}/weekly-hours`, { body: { expectedVersion: schedule.version, days } }),
      a.saved,
    );
    if (ok) onSaved();
  }

  return (
    <Card>
      <form onSubmit={submit}>
        <Stack space="3">
          <Heading as="h2" size="xl">{a.schedules.weekly}</Heading>
          {a.schedules.weekdays.map((day, i) => (
            <fieldset key={day} className="app-fieldset app-day">
              <legend><strong>{day}</strong></legend>
              <Stack space="2">
                {week[i]!.length === 0 && <p className="app-caption">{a.schedules.closed}</p>}
                <Intervals prefix={`w${i}`} day={day} value={week[i]!} disabled={!editable}
                  onChange={(value) => setWeek((w) => w.map((x, d) => (d === i ? value : x)))} />
                {editable && (
                  <div>
                    <Button type="button" variant="outline" aria-label={a.schedules.addIntervalFor(day)}
                      onClick={() => setWeek((w) => w.map((x, d) => (d === i ? [...x, DEFAULT_INTERVAL] : x)))}>{a.schedules.addInterval}</Button>
                  </div>
                )}
              </Stack>
            </fieldset>
          ))}
          {invalid && <Alert tone="danger">{a.schedules.invalidTime}</Alert>}
          <ActionResult state={action} />
          {editable && <div><Button type="submit" loading={action.pending}>{a.schedules.saveWeek}</Button></div>}
        </Stack>
      </form>
    </Card>
  );
}

function Overrides({ schedule, editable, onSaved }: { schedule: Schedule; editable: boolean; onSaved: () => void }) {
  const { base } = useAdmin();
  const action = useAction();
  const [date, setDate] = useState("");
  const [closed, setClosed] = useState(true);
  const [intervals, setIntervals] = useState<Interval[]>([DEFAULT_INTERVAL]);
  const [invalid, setInvalid] = useState(false);
  const path = (day: string) => `${base}/professionals/${schedule.professionalId}/overrides/${day}`;

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const bad = !closed && (intervals.length === 0 || !validIntervals(intervals));
    setInvalid(bad);
    if (bad || !date) return;
    if (await action.run(() => api.put(path(date), { body: { closed, intervals: closed ? [] : intervals } }), a.saved)) onSaved();
  }

  return (
    <Card>
      <Stack space="3">
        <Heading as="h2" size="xl">{a.schedules.overrides}</Heading>
        {schedule.overrides.length === 0 && <p className="app-caption">{a.schedules.overridesEmpty}</p>}
        <ul className="app-list">
          {schedule.overrides.map((o) => (
            <li key={o.localDate} className="app-row app-row-between">
              <span><time dateTime={o.localDate}>{o.localDate}</time>: {o.closed ? a.schedules.closed : o.intervals.map((x) => `${x.from}–${x.to}`).join(", ")}</span>
              {editable && (
                <Button variant="outline" disabled={action.pending} aria-label={`${a.delete} ${o.localDate}`}
                  onClick={async () => { if (await action.run(() => api.request("DELETE", path(o.localDate)), a.saved)) onSaved(); }}>{a.delete}</Button>
              )}
            </li>
          ))}
        </ul>
        {editable && (
          <form onSubmit={submit}>
            <Stack space="3">
              <div className="app-field">
                <Label htmlFor="override-date">{a.date}</Label>
                <Input id="override-date" type="date" required value={date} onChange={(e) => setDate(e.target.value)} />
              </div>
              <Check label={a.schedules.closedDay} checked={closed} onChange={(e) => setClosed(e.target.checked)} />
              {!closed && (
                <>
                  <Intervals prefix="ov" day={a.date} value={intervals} disabled={false} onChange={setIntervals} />
                  <div><Button type="button" variant="outline" onClick={() => setIntervals((x) => [...x, DEFAULT_INTERVAL])}>{a.schedules.addInterval}</Button></div>
                </>
              )}
              {invalid && <Alert tone="danger">{a.schedules.invalidTime}</Alert>}
              <div><Button type="submit" loading={action.pending}>{a.schedules.saveOverride}</Button></div>
            </Stack>
          </form>
        )}
        <ActionResult state={action} />
      </Stack>
    </Card>
  );
}

function Closures() {
  const { base, can } = useAdmin();
  const action = useAction();
  const [revision, setRevision] = useState(0);
  const editable = can("schedule.write.all");

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const element = event.currentTarget;
    const form = new FormData(element);
    const ok = await action.run(
      () => api.put(`${base}/closures/${String(form.get("date"))}`, { body: { reason: String(form.get("reason") ?? "").trim() } }),
      a.saved,
    );
    if (ok) {
      element.reset();
      setRevision((n) => n + 1);
    }
  }

  return (
    <Card>
      <Stack space="3">
        <Heading as="h2" size="xl">{a.schedules.closures}</Heading>
        <PagedList<Closure> key={revision} id={`closures:${revision}`} path={`${base}/closures`} empty={a.schedules.closuresEmpty}>
          {(items) => (
            <ul className="app-list">
              {items.map((c) => (
                <li key={c.id} className="app-row app-row-between">
                  <span><time dateTime={c.localDate}>{c.localDate}</time>{c.reason && `: ${c.reason}`}</span>
                  {editable && (
                    <ConfirmButton label={a.schedules.removeClosure} title={a.schedules.removeClosure} description={c.localDate} pending={action.pending}
                      onConfirm={async () => { if (await action.run(() => api.request("DELETE", `${base}/closures/${c.localDate}`), a.saved)) setRevision((n) => n + 1); }} />
                  )}
                </li>
              ))}
            </ul>
          )}
        </PagedList>
        {editable && (
          <form onSubmit={submit} className="app-row" style={{ alignItems: "end" }}>
            <div className="app-field">
              <Label htmlFor="closure-date">{a.date}</Label>
              <Input id="closure-date" name="date" type="date" required />
            </div>
            <div className="app-field">
              <Label htmlFor="closure-reason">{a.schedules.reason}</Label>
              <Input id="closure-reason" name="reason" maxLength={500} />
            </div>
            <Button type="submit" loading={action.pending}>{a.schedules.saveClosure}</Button>
          </form>
        )}
        <ActionResult state={action} />
      </Stack>
    </Card>
  );
}

function ProfessionalSchedule({ id }: { id: string }) {
  const { base, can, membership } = useAdmin();
  const schedule = useResource(`schedule:${id}`, () => api.get<Schedule>(`${base}/professionals/${id}/schedule`));
  const [shown, setShown] = useState(schedule.data);
  if (schedule.status === "ready" && schedule.data !== shown) setShown(schedule.data);
  if (schedule.status === "error") return <LoadError error={schedule.error} onRetry={schedule.reload} />;
  const data = schedule.data ?? shown;
  if (!data) return <Loading />;
  // Own-scope writes are limited to the member's own profile; the API enforces it.
  const editable = membership.owner || can("schedule.write.all", "schedule.write.own");
  return (
    <>
      <WeeklyEditor key={data.professionalId} schedule={data} editable={editable} onSaved={schedule.reload} />
      <Overrides schedule={data} editable={editable} onSaved={schedule.reload} />
    </>
  );
}

function Schedules() {
  const { base, can, membership } = useAdmin();
  const professionals = useResource(can("catalog.read") ? "schedule-pros" : null, () => fetchAll<AdminProfessional>(`${base}/professionals`));
  const [chosen, setChosen] = useState("");
  const all = can("schedule.read.all");
  const options = (professionals.data ?? []).filter((p) => p.active && (all || p.membershipId === membership.membershipId));
  const id = chosen || options[0]?.id || "";
  return (
    <>
      {can("catalog.read") && professionals.status === "loading" && <Loading />}
      {professionals.status === "error" && <LoadError error={professionals.error} onRetry={professionals.reload} />}
      {(!can("catalog.read") || (professionals.status === "ready" && options.length === 0)) && <Alert>{a.schedules.noProfessional}</Alert>}
      {options.length > 0 && (
        <SelectField id="schedule-pro" label={a.schedules.professional} value={id} onChange={(e) => setChosen(e.target.value)}
          options={options.map((p) => ({ value: p.id, label: p.publicDisplayName }))} />
      )}
      {id && <ProfessionalSchedule key={id} id={id} />}
      {all && <Closures />}
    </>
  );
}

export function SchedulesPage() {
  return (
    <AdminPage title={a.schedules.title} any={["schedule.read.all", "schedule.read.own"]}>
      <Schedules />
    </AdminPage>
  );
}
