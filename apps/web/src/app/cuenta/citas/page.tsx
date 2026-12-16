import type { Metadata } from "next";
import { AppointmentsPage } from "@/components/account/appointments";
import { t } from "@/i18n/es-CR";

export const metadata: Metadata = { title: t.appointments.title };

export default function Page() {
  return <AppointmentsPage />;
}
