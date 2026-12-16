import { t } from "@/i18n/es-CR";
import { formatDateTime, formatMoney, formatTime, totalPrice } from "@/lib/format";
import type { ServiceItem } from "@/lib/types";

export interface SummaryData {
  professionalName: string;
  items: ServiceItem[];
  startAt: string;
  serviceEndAt: string;
  totalServiceMinutes: number;
  bufferMinutes: number;
  timezone: string;
  totalPriceMinor?: number | null;
  currency?: string | null;
}

/** Customer view: expected service end plus one note about the single preparation buffer. */
export function AppointmentSummary({ data }: { data: SummaryData }) {
  const price =
    typeof data.totalPriceMinor === "number" && data.currency ? { priceMinor: data.totalPriceMinor, currency: data.currency } : totalPrice(data.items);
  return (
    <>
      <dl className="app-summary">
        <dt>{t.booking.professional}</dt>
        <dd>{data.professionalName}</dd>
        <dt>{t.booking.services}</dt>
        <dd>
          <ol style={{ margin: 0, paddingInlineStart: "1.25rem" }}>
            {data.items.map((item) => (
              <li key={item.serviceId}>{item.serviceName} ({t.common.minutes(item.durationMinutes)})</li>
            ))}
          </ol>
        </dd>
        <dt>{t.booking.start}</dt>
        <dd><time dateTime={data.startAt}>{formatDateTime(data.startAt, data.timezone)}</time></dd>
        <dt>{t.booking.end}</dt>
        <dd className="app-tnum"><time dateTime={data.serviceEndAt}>{formatTime(data.serviceEndAt, data.timezone)}</time></dd>
        <dt>{t.booking.total}</dt>
        <dd>{t.common.minutes(data.totalServiceMinutes)}</dd>
        {price && (
          <>
            <dt>{t.booking.totalPrice}</dt>
            <dd>{formatMoney(price.priceMinor, price.currency)}</dd>
          </>
        )}
      </dl>
      <p className="app-caption">{t.booking.buffer(data.bufferMinutes)}</p>
      <p className="app-caption">{t.booking.timezone(data.timezone)}</p>
    </>
  );
}
