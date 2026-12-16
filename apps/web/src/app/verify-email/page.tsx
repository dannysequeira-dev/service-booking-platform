import type { Metadata } from "next";
import { VerifyEmail } from "@/components/auth/verify-email";
import { t } from "@/i18n/es-CR";

export const metadata: Metadata = { title: t.auth.verifyTitle };

export default function Page() {
  return <VerifyEmail />;
}
