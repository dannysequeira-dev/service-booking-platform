"use client";
import { Button } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { useState } from "react";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import type { Me, OnboardingRequest } from "@/lib/types";
import { addressFrom, normalizePhone, safeNext } from "@/lib/validation";
import { useApp } from "../app-context";
import { Field, useForm } from "../form";
import { consentPayload, LegalConsents, useLegalDocuments } from "../legal-consents";
import { PROFILE_REQUIRED, ProfileFields } from "../profile-fields";
import { RequireSession } from "../require-session";
import { Alert, PageTitle } from "../ui";

function OnboardingForm({ me, next }: { me: Me; next?: string }) {
  const { slug } = useApp();
  const documents = useLegalDocuments();
  const [done, setDone] = useState(false);
  const form = useForm([...PROFILE_REQUIRED, "email"], async (values) => {
    await api.post("/auth/complete-onboarding", {
      body: {
        givenNames: values.givenNames!.trim(),
        familyNames: values.familyNames!.trim(),
        email: values.email!.trim(),
        whatsappPhone: normalizePhone(values.whatsappPhone!),
        address: addressFrom(values),
        businessSlug: slug,
        ...consentPayload(values),
      } satisfies OnboardingRequest,
    });
    setDone(true);
  });
  if (done) {
    return (
      <>
        <Alert tone="success">{t.auth.onboardingDone}</Alert>
        {!me.emailVerified && <Alert tone="warning">{t.auth.unverifiedNotice}</Alert>}
        {/* Full navigation so the session state is read again. */}
        <Button asChild>
          <a href={safeNext(next, "/reservar")}>{t.common.continue}</a>
        </Button>
      </>
    );
  }
  return (
    <form onSubmit={form.onSubmit}>
      <Stack space="4">
        {form.summary}
        <Field name="email" type="email" label={t.fields.email} defaultValue={me.email} readOnly={Boolean(me.email)} error={form.errors.email} required />
        <ProfileFields errors={form.errors} />
        <LegalConsents documents={documents} />
        <Button type="submit" loading={form.pending} disabled={!(documents.data?.terms && documents.data.privacy)}>{t.common.save}</Button>
      </Stack>
    </form>
  );
}

export function Onboarding({ next }: { next?: string }) {
  return (
    <Stack space="4" className="app-narrow">
      <PageTitle>{t.auth.onboardingTitle}</PageTitle>
      <p className="app-secondary">{t.auth.onboardingLead}</p>
      <RequireSession>{(me) => <OnboardingForm me={me} next={next} />}</RequireSession>
      <Link href="/contacto">{t.footer.contact}</Link>
    </Stack>
  );
}
