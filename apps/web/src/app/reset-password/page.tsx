import type { Metadata } from "next";
import { ResetPassword } from "@/components/auth/reset-password";
import { t } from "@/i18n/es-CR";

export const metadata: Metadata = { title: t.auth.resetTitle };

export default function Page() {
  return <ResetPassword />;
}
