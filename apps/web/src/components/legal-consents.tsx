"use client";
import Link from "next/link";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import type { Business, LegalChoices, LegalDocument, LegalKind, WhatsappChoice } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { useApp } from "./app-context";
import { Alert, Loading, LoadError } from "./ui";

export async function fetchLegalDocument(slug: string, kind: LegalKind) {
  const data = await api.get<LegalDocument[]>(`/b/${slug}/legal/documents`, { query: { kind, locale: "es-CR" } });
  return data[0];
}

export function useLegalDocuments() {
  const { slug } = useApp();
  return useResource(`legal:${slug}`, async () => {
    const [terms, privacy, whatsapp] = await Promise.all(
      (["terms", "privacy", "whatsapp_notice"] as const).map((kind) => fetchLegalDocument(slug, kind)),
    );
    return { terms, privacy, whatsapp };
  });
}

/** `disabled`, `simulated` or `live`; undefined while unknown. */
export function useWhatsappMode(): string | undefined {
  const { slug } = useApp();
  return useResource(`whatsapp-mode:${slug}`, () => api.get<Business>(`/b/${slug}/public/business`)).data?.whatsapp;
}

/** Mandatory acceptance and optional, unchecked WhatsApp consent are separate controls. */
export function LegalConsents({ documents, offerWhatsapp = true }: { documents: ReturnType<typeof useLegalDocuments>; offerWhatsapp?: boolean }) {
  const mode = useWhatsappMode();
  if (documents.status === "loading") return <Loading />;
  if (documents.status === "error") return <LoadError error={documents.error} onRetry={documents.reload} />;
  const { terms, privacy, whatsapp } = documents.data;
  if (!terms || !privacy) return <Alert tone="warning">{t.legal.missing}</Alert>;
  return (
    <>
      <label className="app-check">
        <input type="checkbox" id="acceptTerms" name="acceptTerms" value={terms.id} required />
        <span>{t.legal.acceptTerms} (<Link href="/terminos" target="_blank">{t.legal.read}</Link>)</span>
      </label>
      <label className="app-check">
        <input type="checkbox" id="acknowledgePrivacy" name="acknowledgePrivacy" value={privacy.id} required />
        <span>{t.legal.ackPrivacy} (<Link href="/privacidad" target="_blank">{t.legal.read}</Link>)</span>
      </label>
      <label className="app-check">
        <input type="checkbox" id="processingConsent" name="processingConsent" required />
        <span>{t.legal.processingConsent}</span>
      </label>
      {offerWhatsapp && whatsapp && mode && mode !== "disabled" && (
        <>
          <label className="app-check">
            <input type="checkbox" name="whatsappConsent" value={whatsapp.id} />
            <span>{mode === "simulated" ? t.legal.whatsappOptInSimulated : t.legal.whatsappOptIn}</span>
          </label>
          <details>
            <summary>{t.legal.whatsappNotice}</summary>
            <p className="app-secondary" style={{ whiteSpace: "pre-wrap" }}>{whatsapp.content}</p>
          </details>
        </>
      )}
    </>
  );
}

/** `LegalChoices` of the API; the document ids travel as checkbox values. */
export function legalChoices(values: Record<string, string>): LegalChoices {
  return {
    termsDocumentId: values.acceptTerms ?? "",
    privacyDocumentId: values.acknowledgePrivacy ?? "",
    acceptTerms: Boolean(values.acceptTerms),
    acknowledgePrivacy: Boolean(values.acknowledgePrivacy),
    processingConsent: Boolean(values.processingConsent),
  };
}

export function consentPayload(values: Record<string, string>): { legal: LegalChoices; whatsappConsent: WhatsappChoice } {
  return {
    legal: legalChoices(values),
    whatsappConsent: { granted: Boolean(values.whatsappConsent), noticeDocumentId: values.whatsappConsent || undefined },
  };
}
