import { t } from "@/i18n/es-CR";
import type { Business } from "@/lib/types";

export function ContactDetails({ business }: { business: Business }) {
  if (!business.contactEmail && !business.contactPhone && !business.address) {
    return <p className="app-secondary">{t.home.noContact}</p>;
  }
  return (
    <address style={{ fontStyle: "normal" }}>
      {business.address && <div>{business.address}</div>}
      {business.contactPhone && <div><a href={`tel:${business.contactPhone}`}>{business.contactPhone}</a></div>}
      {business.contactEmail && <div><a href={`mailto:${business.contactEmail}`}>{business.contactEmail}</a></div>}
    </address>
  );
}
