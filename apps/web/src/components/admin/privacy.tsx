"use client";
import { Badge, Button, Card, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import Link from "next/link";
import { useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import { formatDateTime } from "@/lib/format";
import type { PrivacyRequest, PrivacyReview } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { ActionResult, Check, ConfirmButton, PagedList, SelectField, TextArea } from "./common";
import { AdminPage, useAdmin } from "./shell";

function download(name: string, data: unknown) {
  const url = URL.createObjectURL(new Blob([JSON.stringify(data, null, 2)], { type: "application/json" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  URL.revokeObjectURL(url);
}

function RequestCard({ request, onChanged }: { request: PrivacyRequest; onChanged: () => void }) {
  const { base, business } = useAdmin();
  const action = useAction();
  const [identity, setIdentity] = useState(request.identityMethod ?? "");
  const [note, setNote] = useState(request.note ?? "");
  const [due, setDue] = useState("");
  const [dueReason, setDueReason] = useState("");
  const [includeNotes, setIncludeNotes] = useState(false);
  const { id } = request;
  const path = `${base}/privacy-requests/${id}`;
  const open = request.status === "received" || request.status === "in_review";

  async function review(status?: "in_review" | "fulfilled" | "rejected") {
    const body: PrivacyReview = {
      status,
      identityMethod: identity && identity !== request.identityMethod ? (identity as PrivacyReview["identityMethod"]) : undefined,
      note: note.trim() || undefined,
      // End of the chosen day, on this device's clock.
      dueAt: due ? new Date(`${due}T23:59:00`).toISOString() : undefined,
      dueReason: due ? dueReason.trim() || undefined : undefined,
    };
    if (await action.run(() => api.patch(path, { body }), a.saved)) onChanged();
  }
  async function exportData() {
    await action.run(async () => {
      download(`datos-${id}.json`, await api.get<unknown>(`${path}/export`, { query: { includeNotes: includeNotes ? "true" : undefined } }));
    }, a.privacy.exported);
  }
  async function anonymize() {
    if (await action.run(() => api.post(`${path}/anonymize`), a.privacy.anonymized)) onChanged();
  }
  const when = (instant: string) => <time dateTime={instant}>{formatDateTime(instant, business.timezone)}</time>;

  return (
    <Card as="li" padding="sm">
      <Stack space="3">
        <div className="app-row app-row-between">
          <Heading as="h2" size="lg">{t.privacyRequests.types[request.type] ?? request.type}: {request.clientName || a.privacy.noName}</Heading>
          <Badge variant="outline">{t.privacyRequests.status[request.status] ?? request.status}</Badge>
        </div>
        <p className="app-caption">{a.privacy.received} {when(request.receivedAt)} · {a.privacy.due} {when(request.dueAt)}</p>
        {request.details && <p className="app-secondary" style={{ whiteSpace: "pre-wrap" }}>{request.details}</p>}
        {request.type === "correction" && request.clientId && <Link href={`/admin/clientes/${request.clientId}`}>{a.privacy.correct}</Link>}
        {open ? (
          <>
            <div className="app-filters">
              <SelectField id={`identity-${id}`} label={a.privacy.identity} value={identity} onChange={(e) => setIdentity(e.target.value)}
                options={[{ value: "", label: a.privacy.identityNone }, ...Object.entries(a.privacy.identityMethods).map(([value, label]) => ({ value, label }))]} />
              <div className="app-field">
                <Label htmlFor={`due-${id}`}>{a.privacy.newDue}</Label>
                <Input id={`due-${id}`} type="date" value={due} onChange={(e) => setDue(e.target.value)} />
              </div>
            </div>
            {due && <TextArea id={`due-reason-${id}`} label={a.privacy.dueReason} maxLength={500} value={dueReason} onChange={(e) => setDueReason(e.target.value)} />}
            <TextArea id={`note-${id}`} label={a.privacy.note} maxLength={1000} value={note} onChange={(e) => setNote(e.target.value)} />
            <div className="app-row">
              <Button variant="outline" loading={action.pending} onClick={() => review()}>{a.privacy.save}</Button>
              {request.status === "received" && <Button loading={action.pending} onClick={() => review("in_review")}>{a.privacy.start}</Button>}
              {request.status === "in_review" && <Button loading={action.pending} onClick={() => review("fulfilled")}>{a.privacy.fulfill}</Button>}
              <Button variant="outline" disabled={!note.trim()} loading={action.pending} onClick={() => review("rejected")}>{a.privacy.reject}</Button>
            </div>
          </>
        ) : (
          request.note && <p className="app-secondary">{request.note}</p>
        )}
        {request.identityMethod ? (
          <>
            <Check label={a.privacy.exportNotes} checked={includeNotes} onChange={(e) => setIncludeNotes(e.target.checked)} />
            <div><Button variant="outline" loading={action.pending} onClick={exportData}>{a.privacy.export}</Button></div>
          </>
        ) : open ? <p className="app-caption">{a.privacy.exportNeedsIdentity}</p> : null}
        {request.type === "deletion" && request.status === "in_review" && (
          <div>
            <ConfirmButton variant="destructive" label={a.privacy.anonymize} title={a.privacy.anonymizeTitle} description={a.privacy.anonymizeLead}
              pending={action.pending} onConfirm={anonymize} />
          </div>
        )}
        <ActionResult state={action} />
      </Stack>
    </Card>
  );
}

function Queue() {
  const { base } = useAdmin();
  const [status, setStatus] = useState("");
  return (
    <>
      <SelectField id="privacy-status" label={a.privacy.filter} value={status} onChange={(e) => setStatus(e.target.value)}
        options={[{ value: "", label: a.any }, ...Object.entries(t.privacyRequests.status).map(([value, label]) => ({ value, label }))]} />
      <PagedList<PrivacyRequest> id="privacy-queue" path={`${base}/privacy-requests`} query={{ status }} empty={a.privacy.empty}>
        {(items, reload) => (
          <ul className="app-list app-plain">
            {items.map((r) => <RequestCard key={r.id} request={r} onChanged={reload} />)}
          </ul>
        )}
      </PagedList>
    </>
  );
}

export function PrivacyAdminPage() {
  return (
    <AdminPage title={a.privacy.title} any={["privacy.manage"]}>
      <Queue />
    </AdminPage>
  );
}
