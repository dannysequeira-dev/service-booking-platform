"use client";
import { Button } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { useEffect, useState } from "react";
import { t } from "@/i18n/es-CR";
import { api, errorCode, errorMessage } from "@/lib/api";
import type { AcceptRequest } from "@/lib/types";
import { useApp } from "../app-context";
import { Field, useForm } from "../form";
import { Alert, Loading, LoadError, PageTitle } from "../ui";
import { useLinkToken } from "./use-link-token";

const INVITE_KEY = "invite-token";

export function AcceptInvite() {
  const linkRef = useLinkToken();
  const { session } = useApp();
  const [done, setDone] = useState(false);
  const [state, setState] = useState<{ pending?: boolean; error?: string }>({});

  // The invite must survive the sign-in round trip, in this tab only.
  useEffect(() => {
    if (linkRef.current) window.sessionStorage.setItem(INVITE_KEY, linkRef.current);
    else linkRef.current = window.sessionStorage.getItem(INVITE_KEY) ?? "";
  }, [linkRef]);

  async function send(account?: Omit<AcceptRequest, "token">) {
    await api.post("/auth/accept-invite", { body: { token: linkRef.current, ...account } satisfies AcceptRequest });
    window.sessionStorage.removeItem(INVITE_KEY);
    setDone(true);
    // Accepting while signed in rotates the session cookie, and the CSRF token with it.
    api.resetCsrf();
    session.reload();
  }

  // Invited mailbox without a verified account: the token proves it and these create the account.
  const form = useForm(
    ["givenNames", "familyNames", "password"],
    async (values) => {
      if (!linkRef.current) return setState({ error: t.auth.missingToken });
      try {
        await send({ givenNames: values.givenNames!.trim(), familyNames: values.familyNames!.trim(), password: values.password });
      } catch (error) {
        if (errorCode(error) === "UNAUTHENTICATED") return setState({ error: t.auth.inviteSignIn });
        throw error;
      }
    },
    ["password"],
  );

  async function acceptSignedIn() {
    if (!linkRef.current) return setState({ error: t.auth.missingToken });
    setState({ pending: true });
    try {
      await send();
    } catch (error) {
      setState({ error: errorMessage(error) });
    }
  }

  return (
    <Stack space="4" className="app-narrow">
      <PageTitle>{t.auth.inviteTitle}</PageTitle>
      {done ? (
        <>
          <Alert tone="success">{t.auth.inviteDone}</Alert>
          {!session.data && <Link href="/ingresar">{t.auth.login}</Link>}
        </>
      ) : (
        <>
          <p className="app-secondary">{t.auth.inviteLead}</p>
          {state.error && <Alert tone="danger">{state.error}</Alert>}
          {session.status === "loading" && <Loading />}
          {session.status === "error" && <LoadError error={session.error} onRetry={session.reload} />}
          {session.data && <Button onClick={acceptSignedIn} loading={state.pending}>{t.auth.inviteAction}</Button>}
          {session.status === "ready" && !session.data && (
            <>
              <Link href="/ingresar?next=%2Faccept-invite">{t.auth.haveAccount}</Link>
              <form onSubmit={form.onSubmit} noValidate>
                <Stack space="4">
                  {form.summary}
                  <Field name="givenNames" label={t.fields.givenNames} error={form.errors.givenNames} autoComplete="given-name" maxLength={120} required />
                  <Field name="familyNames" label={t.fields.familyNames} error={form.errors.familyNames} autoComplete="family-name" maxLength={120} required />
                  <Field name="password" type="password" label={t.fields.password} hint={t.fields.passwordHint} error={form.errors.password} autoComplete="new-password" required />
                  <Button type="submit" loading={form.pending}>{t.auth.inviteCreate}</Button>
                </Stack>
              </form>
            </>
          )}
        </>
      )}
    </Stack>
  );
}
