import type { Metadata } from "next";
import { BookingPage } from "@/components/booking/booking-page";
import { t } from "@/i18n/es-CR";
import { first, type SearchParams } from "@/lib/params";

export const metadata: Metadata = { title: t.booking.title };

export default async function Page({ searchParams }: { searchParams: SearchParams }) {
  return <BookingPage rescheduleId={first((await searchParams).reprogramar)} />;
}
