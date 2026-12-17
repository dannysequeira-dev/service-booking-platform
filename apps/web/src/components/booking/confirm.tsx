"use client";
import { Button } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { type FormEvent, useState } from "react";
import { t } from "@/i18n/es-CR";
import { api, errorMessage } from "@/lib/api";
import type { Business, Me, Profile } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { fetchLegalDocument, LegalConsents, legalChoices, useLegalDocuments, useWhatsappMode } from "../legal-consents";
import { Alert } from "../ui";

/** Re-acceptance of new mandatory versions before booking. */
export function AcceptLegal({ onAccepted }: { onAccepted: () => void }) {
  const { slug } = useApp();
  const documents = useLegalDocuments();
  const [state, setState] = useState<{ pending?: boolean; error?: string }>({});
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const values = Object.fromEntries(new FormData(event.currentTarget)) as Record<string, string>;
    setState({ pending: true });
    try {
      await api.post(`/b/${slug}/me/legal/acceptances`, { body: legalChoices(values) });
      onAccepted();
    } catch (error) {
      setState({ error: errorMessage(error) });
    }
  }
  return (
    <form onSubmit={submit}>
      <Stack space="3">
        <LegalConsents documents={documents} offerWhatsapp={false} />
        {state.error && <Alert tone="danger">{state.error}</Alert>}
        <Button type="submit" variant="outline" loading={state.pending}>{t.booking.acceptLegal}</Button>
      </Stack>
    </form>
  );
}

function WhatsappOptIn({ onChange }: { onChange: (noticeId: string | null) => void }) {
  const { slug } = useApp();
  const data = useResource(`wa-notice:${slug}`, () => fetchLegalDocument(slug, "whatsapp_notice"));
  const notice = data.data;
  const mode = useWhatsappMode();
  if (!notice || !mode || mode === "disabled") return null;
  return (
    <div>
      <label className="app-check">
        <input type="checkbox" onChange={(e) => onChange(e.target.checked ? notice.id : null)} />
        <span>{mode === "simulated" ? t.legal.whatsappOptInSimulated : t.legal.whatsappOptIn}</span>
      </label>
      <details>
        <summary>{t.legal.whatsappNotice}</summary>
        <p className="app-secondary" style={{ whiteSpace: "pre-wrap" }}>{notice.content}</p>
      </details>
    </div>
  );
}

export type ConfirmFailureState = { code: string; message: string } | null;

export function ConfirmActions({ business, reschedule, pending, failure, onConfirm, onLegalAccepted }: {
  business?: Business;
  reschedule: boolean;
  pending: boolean;
  failure: ConfirmFailureState;
  onConfirm: (whatsappNoticeId: string | null) => void;
  onLegalAccepted: () => void;
}) {
  const { slug, session } = useApp();
  const [noticeId, setNoticeId] = useState<string | null>(null);
  const me: Me | null | undefined = session.data;
  const cutoff = business?.policy?.cancellationCutoffMinutes;
  const complete = Boolean(me?.customerProfiles.some((p) => p.businessSlug === slug && p.complete));
  const profile = useResource(complete ? `confirm-profile:${slug}` : null, () => api.get<Profile>(`/b/${slug}/me/profile`));
  const needsProfile = (me && !complete) || failure?.code === "PROFILE_INCOMPLETE";
  const needsLegal = profile.data?.legalCurrent === false || failure?.code === "LEGAL_REQUIRED";

  return (
    <Stack space="4">
      <div>
        <strong>{t.booking.policy}</strong>
        <p className="app-secondary">{cutoff === undefined ? t.booking.policyUnknown : t.booking.policyText(cutoff)}</p>
      </div>
      {failure && failure.code !== "QUOTE_CHANGED" && <Alert tone="danger">{failure.message}</Alert>}
      {session.status === "ready" && !me && (
        <Alert>
          <p><strong>{t.booking.signInTitle}</strong></p>
          <p>{t.booking.signInLead}</p>
          <div className="app-row">
            <Button asChild><Link href="/ingresar?next=%2Freservar">{t.auth.login}</Link></Button>
            <Button asChild variant="outline"><Link href="/registro?next=%2Freservar">{t.auth.register}</Link></Button>
          </div>
        </Alert>
      )}
      {me && !me.emailVerified && (
        <Alert tone="warning">
          <p>{t.auth.unverifiedNotice}</p>
          <Link href="/verify-email">{t.auth.verifyTitle}</Link>
        </Alert>
      )}
      {needsProfile && <Link href="/onboarding?next=%2Freservar">{t.booking.completeProfile}</Link>}
      {needsLegal && (
        <AcceptLegal onAccepted={() => {
          profile.reload();
          onLegalAccepted();
        }} />
      )}
      {me && (
        <>
          {!reschedule && profile.data?.whatsappConsent === false && <WhatsappOptIn onChange={setNoticeId} />}
          <Button loading={pending} disabled={!me.emailVerified || !complete || needsLegal} onClick={() => onConfirm(noticeId)}>
            {pending ? t.booking.confirming : reschedule ? t.booking.confirmReschedule : t.booking.confirm}
          </Button>
        </>
      )}
    </Stack>
  );
}
