"use client";
import { Button } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { useState } from "react";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import { Field, useForm } from "../form";
import { Alert, PageTitle } from "../ui";
import { useLinkToken } from "./use-link-token";

export function ResetPassword() {
  const linkRef = useLinkToken();
  const [done, setDone] = useState(false);
  const [missing, setMissing] = useState(false);
  const form = useForm(
    ["newPassword"],
    async (values) => {
      if (!linkRef.current) return setMissing(true);
      await api.post("/auth/reset-password", { body: { token: linkRef.current, newPassword: values.newPassword } });
      setDone(true);
    },
    ["newPassword"],
  );
  return (
    <Stack space="4" className="app-narrow">
      <PageTitle>{t.auth.resetTitle}</PageTitle>
      {done ? (
        <>
          <Alert tone="success">{t.auth.resetDone}</Alert>
          <Link href="/ingresar">{t.auth.login}</Link>
        </>
      ) : (
        <form onSubmit={form.onSubmit} noValidate>
          <Stack space="4">
            {form.summary}
            {missing && <Alert tone="danger">{t.auth.missingToken}</Alert>}
            <Field name="newPassword" type="password" label={t.fields.newPassword} hint={t.fields.passwordHint} error={form.errors.newPassword} autoComplete="new-password" required />
            <Button type="submit" loading={form.pending}>{t.auth.resetAction}</Button>
          </Stack>
        </form>
      )}
    </Stack>
  );
}
