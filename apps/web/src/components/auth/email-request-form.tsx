"use client";
import { Button } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { useState } from "react";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import { Field, useForm } from "../form";
import { Alert } from "../ui";

/** Forgot password and resend verification: always the same generic answer. */
export function EmailRequestForm({ path, action }: { path: "/auth/forgot-password" | "/auth/resend-verification"; action: string }) {
  const [sent, setSent] = useState(false);
  const form = useForm(["email"], async (values) => {
    await api.post(path, { body: { email: values.email!.trim() } });
    setSent(true);
  });
  if (sent) return <Alert tone="success">{t.auth.genericSent}</Alert>;
  return (
    <form onSubmit={form.onSubmit} noValidate>
      <Stack space="4">
        {form.summary}
        <Field name="email" type="email" label={t.fields.email} error={form.errors.email} autoComplete="email" required />
        <Button type="submit" variant="outline" loading={form.pending}>{action}</Button>
      </Stack>
    </form>
  );
}
