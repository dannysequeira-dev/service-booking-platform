"use client";
import { Button } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { useState } from "react";
import { t } from "@/i18n/es-CR";
import { api, errorMessage } from "@/lib/api";
import { Alert, PageTitle } from "../ui";
import { EmailRequestForm } from "./email-request-form";
import { useLinkToken } from "./use-link-token";

/** Consumption needs an explicit click so mail scanners cannot use the token. */
export function VerifyEmail() {
  const linkRef = useLinkToken();
  const [state, setState] = useState<{ pending?: boolean; done?: boolean; error?: string }>({});

  async function verify() {
    if (!linkRef.current) return setState({ error: t.auth.missingToken });
    setState({ pending: true });
    try {
      await api.post("/auth/verify-email", { body: { token: linkRef.current } });
      setState({ done: true });
    } catch (error) {
      setState({ error: errorMessage(error) });
    }
  }

  return (
    <Stack space="4" className="app-narrow">
      <PageTitle>{t.auth.verifyTitle}</PageTitle>
      {state.done ? (
        <>
          <Alert tone="success">{t.auth.verified}</Alert>
          <Link href="/ingresar">{t.auth.login}</Link>
        </>
      ) : (
        <>
          <p className="app-secondary">{t.auth.verifyLead}</p>
          {state.error && <Alert tone="danger">{state.error}</Alert>}
          <Button onClick={verify} loading={state.pending}>{t.auth.verifyAction}</Button>
          <details>
            <summary>{t.auth.resend}</summary>
            <EmailRequestForm path="/auth/resend-verification" action={t.auth.resend} />
          </details>
        </>
      )}
    </Stack>
  );
}
