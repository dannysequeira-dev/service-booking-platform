"use client";
import { t } from "@/i18n/es-CR";
import { today } from "@/lib/admin";
import { api } from "@/lib/api";
import { addDays } from "@/lib/format";
import type { Availability } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { DateNavigator, SlotGrid } from "../booking/steps";
import { Alert, Loading, LoadError } from "../ui";
import { useAdmin } from "./shell";

export function useAvailability(serviceIds: string, professionalId: string, date: string, excludeAppointmentId?: string) {
  const { base } = useAdmin();
  return useResource(serviceIds && professionalId ? `admin-slots:${serviceIds}:${professionalId}:${date}` : null, () =>
    api.get<Availability>(`${base}/availability`, {
      query: { serviceIds, professionalId, fromLocalDate: date, toLocalDate: date, excludeAppointmentId },
    }),
  );
}

export function SlotPicker({ availability, date, selected, onDate, onSelect }: {
  availability: ReturnType<typeof useAvailability>;
  date: string;
  selected: string | null;
  onDate: (date: string) => void;
  onSelect: (startAt: string) => void;
}) {
  const { business } = useAdmin();
  const min = today(business.timezone);
  return (
    <>
      <DateNavigator date={date} min={min} max={addDays(min, business.policy.horizonDays)} onChange={onDate} />
      <p className="app-caption">{t.booking.timezone(business.timezone)}</p>
      {availability.status === "loading" && <Loading />}
      {availability.status === "error" && <LoadError error={availability.error} onRetry={availability.reload} />}
      {availability.status === "ready" &&
        (availability.data.slots.length === 0 ? (
          <Alert>{t.booking.noSlots}</Alert>
        ) : (
          <SlotGrid slots={availability.data.slots} timezone={availability.data.timezone} selected={selected} onSelect={onSelect} />
        ))}
    </>
  );
}
