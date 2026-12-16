import { Badge, Button, Label } from "@neshel-ui/components";
import { Inline } from "@neshel-ui/layout";
import { t } from "@/i18n/es-CR";
import { addDays, formatMoney, slotLabels } from "@/lib/format";
import type { Professional, Service, Slot } from "@/lib/types";
import { Avatar, specialtyNames } from "../ui";

export function ServicesStep({ services, selected, onToggle }: { services: Service[]; selected: string[]; onToggle: (id: string) => void }) {
  return (
    <fieldset className="app-fieldset">
      <legend className="neshel-visually-hidden">{t.booking.chooseServices}</legend>
      <div className="app-list">
        {services.map((s) => (
          <label key={s.id} className="app-choice">
            <input type="checkbox" checked={selected.includes(s.id)} onChange={() => onToggle(s.id)} />
            <span>
              <strong>{s.name}</strong>
              {s.description && <span className="app-secondary" style={{ display: "block" }}>{s.description}</span>}
              <span className="app-caption" style={{ display: "block" }}>
                {[
                  s.defaultDurationMinutes && t.common.minutes(s.defaultDurationMinutes),
                  typeof s.priceMinor === "number" && s.currency && formatMoney(s.priceMinor, s.currency),
                ].filter(Boolean).join(" · ")}
              </span>
            </span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

export function ProfessionalStep({ professionals, selected, onSelect }: { professionals: Professional[]; selected: string | null; onSelect: (id: string) => void }) {
  return (
    <fieldset className="app-fieldset">
      <legend className="neshel-visually-hidden">{t.booking.chooseProfessional}</legend>
      <div className="app-list">
        {professionals.map((p) => (
          <label key={p.id} className="app-choice">
            <input type="radio" name="professional" checked={selected === p.id} onChange={() => onSelect(p.id)} />
            <Avatar name={p.displayName} photoUrl={p.photoUrl} />
            <span>
              <strong>{p.displayName}</strong>
              {p.bio && <span className="app-secondary" style={{ display: "block" }}>{p.bio}</span>}
              <Inline space="2" wrap>
                {specialtyNames(p.specialties).map((name) => (
                  <Badge key={name} variant="outline">{name}</Badge>
                ))}
              </Inline>
              {(p.services ?? []).map((item) => (
                <span key={item.serviceId} className="app-caption" style={{ display: "block" }}>
                  {item.serviceName}: {t.common.minutes(item.durationMinutes)}
                  {typeof item.priceMinor === "number" && item.currency ? ` · ${formatMoney(item.priceMinor, item.currency)}` : ""}
                </span>
              ))}
              {p.totalServiceMinutes !== undefined && (
                <span style={{ display: "block", fontWeight: 600 }}>{t.booking.total}: {t.common.minutes(p.totalServiceMinutes)}</span>
              )}
            </span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

export function DateNavigator({ date, min, max, onChange }: { date: string; min: string; max?: string; onChange: (date: string) => void }) {
  return (
    <div className="app-row" style={{ alignItems: "end" }}>
      <Button variant="outline" disabled={date <= min} onClick={() => onChange(addDays(date, -1))}>{t.booking.previousDay}</Button>
      <div className="app-field">
        <Label htmlFor="date">{t.booking.date}</Label>
        <input id="date" type="date" className="neshel-input" value={date} min={min} max={max}
          onChange={(e) => e.target.value >= min && onChange(e.target.value)} />
      </div>
      <Button variant="outline" disabled={Boolean(max && date >= max)} onClick={() => onChange(addDays(date, 1))}>{t.booking.nextDay}</Button>
    </div>
  );
}

export function SlotGrid({ slots, timezone, selected, onSelect }: { slots: Slot[]; timezone: string; selected: string | null; onSelect: (startAt: string) => void }) {
  const labels = slotLabels(slots.map((s) => s.startAt), timezone);
  return (
    <div className="app-slots" role="group" aria-label={t.booking.chooseTime}>
      {slots.map((slot, i) => (
        <button key={slot.startAt} type="button" className="app-slot" aria-pressed={selected === slot.startAt} onClick={() => onSelect(slot.startAt)}>
          <time dateTime={slot.startAt}>{labels[i]}</time>
        </button>
      ))}
    </div>
  );
}
