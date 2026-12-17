import { admin, errorCode, me, ok, send } from "../lib/api.ts";
import { availability, type Slot } from "../lib/data.ts";
import { expect, test } from "../lib/test.ts";
import { localDay, utc } from "../lib/time.ts";

const starts = (slots: Slot[]) => slots.map((s) => s.startAt.slice(0, 16));

test("60+45+75 blocks 210 minutes once: one winner, next start 12:30", async ({ catalog, customer }) => {
  const day = localDay(4);
  const all = catalog.services.map((s) => s.id);
  const corte = [catalog.services[1]!.id];
  const before = await availability(customer.api, all, catalog.ana.id, day);
  expect(before.totalServiceMinutes).toBe(180);
  const nine = before.slots.find((s) => s.startAt.startsWith(utc(day, "09:00")))!;
  expect(Date.parse(nine.serviceEndAt) - Date.parse(nine.startAt)).toBe(180 * 60_000);
  expect(Date.parse(nine.blockedUntilAt) - Date.parse(nine.startAt)).toBe(210 * 60_000);

  // Two requests race; exactly one gets through.
  const body = { serviceIds: all, professionalId: catalog.ana.id, startAt: nine.startAt, quoteFingerprint: before.quoteFingerprint };
  const race = await Promise.all([1, 2].map((n) =>
    send(customer.api, "POST", `${me}/appointments`, body, { "idempotency-key": `race-${n}-${catalog.ana.id}` })));
  expect(race.map((r) => r.status()).sort()).toEqual([201, 409]);
  expect(await errorCode(race.find((r) => r.status() === 409)!)).toBe("SLOT_UNAVAILABLE");

  const free = starts((await availability(customer.api, corte, catalog.ana.id, day)).slots);
  for (const blocked of ["09:00", "11:45", "12:00", "12:15"]) expect(free).not.toContain(utc(day, blocked));
  expect(free).toContain(utc(day, "12:30"));
  // Another professional is not affected.
  expect(starts((await availability(customer.api, corte, catalog.sole.id, day)).slots)).toContain(utc(day, "09:00"));
});

test("service plus buffer never crosses a break or closing time, and an exact fit is accepted", async ({ catalog, ownerApi }) => {
  const day = localDay(5);
  const all = catalog.services.map((s) => s.id);
  // Leo: 165 + 30 = 195 minutes, open 08:00-12:00 and 13:00-19:00.
  const leo = await availability(ownerApi, all, catalog.leo.id, day);
  expect(leo.totalServiceMinutes).toBe(165);
  const got = starts(leo.slots);
  expect(got).toContain(utc(day, "08:45"));
  expect(got).not.toContain(utc(day, "09:00"));
  expect(got).toContain(utc(day, "15:45"));
  expect(got).not.toContain(utc(day, "16:00"));

  // A window of exactly 210 minutes fits Ana's bundle once; 209 fits nothing.
  const override = (to: string) =>
    ok(send(ownerApi, "PUT", `${admin}/professionals/${catalog.ana.id}/overrides/${day}`, { closed: false, intervals: [{ from: "09:00", to }] }));
  await override("12:30");
  expect(starts((await availability(ownerApi, all, catalog.ana.id, day)).slots)).toEqual([utc(day, "09:00")]);
  await override("12:29");
  expect((await availability(ownerApi, all, catalog.ana.id, day)).slots).toEqual([]);
});
