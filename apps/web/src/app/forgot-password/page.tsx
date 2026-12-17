import { Stack } from "@neshel-ui/layout";
import type { Metadata } from "next";
import Link from "next/link";
import { EmailRequestForm } from "@/components/auth/email-request-form";
import { PageTitle } from "@/components/ui";
import { t } from "@/i18n/es-CR";

export const metadata: Metadata = { title: t.auth.forgotTitle };

export default function Page() {
  return (
    <Stack space="4" className="app-narrow">
      <PageTitle>{t.auth.forgotTitle}</PageTitle>
      <EmailRequestForm path="/auth/forgot-password" action={t.auth.forgotAction} />
      <Link href="/ingresar">{t.auth.login}</Link>
    </Stack>
  );
}
