"use client";
import { ApiError } from "@booking/api-client";
import { Button } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { type FormEvent, useState } from "react";
import { t } from "@/i18n/es-CR";
import { api, errorCode, errorMessage } from "@/lib/api";
import type { VerifyEmailRequest } from "@/lib/types";
import { useApp } from "../app-context";
import { Field } from "../form";
import { Alert, PageTitle } from "../ui";
import { EmailRequestForm } from "./email-request-form";
import { useLinkToken } from "./use-link-token";

/** Consumption needs an explicit click so mail scanners cannot use the token. */
export function VerifyEmail() {
  const linkRef = useLinkToken();
  const { session } = useApp();
  const [state, setState] = useState<{ pending?: boolean; done?: boolean; error?: string; field?: string }>({});

  // The server requires the password unless the visitor is signed in as that account.
  async function verify(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!linkRef.current) return setState({ error: t.auth.missingToken });
    const password = String(new FormData(event.currentTarget).get("password") ?? "");
    if (!password && !session.data) return setState({ field: "required" });
    setState({ pending: true });
    try {
      await api.post("/auth/verify-email", { body: { token: linkRef.current, ...(password ? { password } : {}) } satisfies VerifyEmailRequest });
      setState({ done: true });
      if (session.data) session.reload();
    } catch (error) {
      const field = error instanceof ApiError ? error.fieldErrors.find((f) => f.field === "password")?.code : undefined;
      setState(field ? { field } : { error: errorCode(error) === "RATE_LIMITED" ? t.auth.verifyLimited : errorMessage(error) });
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
          <form onSubmit={verify} noValidate>
            <Stack space="4">
              {/* Accounts created through a provider have no password: the session proves them. */}
              {session.data && !session.data.hasPassword ? null : (
                <Field name="password" type="password" label={t.fields.password} autoComplete="current-password"
                  hint={session.data ? t.auth.verifyPasswordSignedIn : t.auth.verifyPassword} error={state.field} required={!session.data} />
              )}
              {session.status === "ready" && !session.data && (
                <p className="app-caption">{t.auth.verifyProviderOnly} <Link href="/ingresar">{t.auth.login}</Link></p>
              )}
              <Button type="submit" loading={state.pending}>{t.auth.verifyAction}</Button>
            </Stack>
          </form>
          <details>
            <summary>{t.auth.resend}</summary>
            <EmailRequestForm path="/auth/resend-verification" action={t.auth.resend} />
          </details>
        </>
      )}
    </Stack>
  );
}
