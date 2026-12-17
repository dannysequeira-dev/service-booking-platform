"use client";
import { Button } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { useState } from "react";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import type { RegisterRequest } from "@/lib/types";
import { addressFrom, normalizePhone, safeNext } from "@/lib/validation";
import { useApp } from "../app-context";
import { Field, useForm } from "../form";
import { consentPayload, LegalConsents, useLegalDocuments } from "../legal-consents";
import { PROFILE_REQUIRED, ProfileFields } from "../profile-fields";
import { Alert, PageTitle } from "../ui";
import { ProviderButtons } from "./login-form";

export function RegisterForm({ next }: { next?: string }) {
  const { slug } = useApp();
  const documents = useLegalDocuments();
  const [done, setDone] = useState(false);
  const form = useForm(
    [...PROFILE_REQUIRED, "email", "password"],
    async (values) => {
      await api.post("/auth/register", {
        body: {
          givenNames: values.givenNames!.trim(),
          familyNames: values.familyNames!.trim(),
          email: values.email!.trim(),
          password: values.password!,
          whatsappPhone: normalizePhone(values.whatsappPhone!),
          address: addressFrom(values),
          businessSlug: slug,
          ...consentPayload(values),
        } satisfies RegisterRequest,
      });
      setDone(true);
    },
    ["password"],
  );
  const login = `/ingresar${next ? `?next=${encodeURIComponent(safeNext(next))}` : ""}`;

  if (done) {
    return (
      <Stack space="4" className="app-narrow">
        <PageTitle>{t.auth.register}</PageTitle>
        <Alert tone="success">{t.auth.registerDone}</Alert>
        <Link href={login}>{t.auth.login}</Link>
      </Stack>
    );
  }
  const canSubmit = Boolean(documents.data?.terms && documents.data.privacy);
  return (
    <Stack space="6" className="app-narrow">
      <PageTitle>{t.auth.register}</PageTitle>
      <form onSubmit={form.onSubmit}>
        <Stack space="4">
          {form.summary}
          <Field name="email" type="email" label={t.fields.email} error={form.errors.email} autoComplete="email" required />
          <Field name="password" type="password" label={t.fields.password} hint={t.fields.passwordHint} error={form.errors.password} autoComplete="new-password" minLength={10} required />
          <ProfileFields errors={form.errors} />
          <LegalConsents documents={documents} />
          <Button type="submit" fullWidth loading={form.pending} disabled={!canSubmit}>{t.auth.register}</Button>
        </Stack>
      </form>
      <ProviderButtons next={next} />
      <Link href={login}>{t.auth.haveAccount}</Link>
    </Stack>
  );
}
