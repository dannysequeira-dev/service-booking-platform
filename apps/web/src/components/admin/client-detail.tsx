"use client";
import { Badge, Button, Card } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import Link from "next/link";
import { type FormEvent, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import type { ClientDetail, ClientInput, ClientNote, StaffWhatsappRequest } from "@/lib/clients";
import { formatDateTime } from "@/lib/format";
import type { Appointment, WhatsappVerificationRequest } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { fetchLegalDocument, useWhatsappMode } from "../legal-consents";
import { Alert, Loading, LoadError } from "../ui";
import { ClientForm } from "./client-form";
import { ActionResult, Check, ConfirmButton, PagedList, SelectField, TextArea } from "./common";
import { AdminPage, useAdmin } from "./shell";

function Whatsapp({ client, onSaved }: { client: ClientDetail; onSaved: () => void }) {
  const { slug } = useApp();
  const { base } = useAdmin();
  const action = useAction();
  const mode = useWhatsappMode();
  const off = !mode || mode === "disabled";
  const [checked, setChecked] = useState(false);
  const [proof, setProof] = useState<NonNullable<WhatsappVerificationRequest["method"]>>("in_person");
  const notice = useResource(`wa-notice:${slug}`, () => fetchLegalDocument(slug, "whatsapp_notice"));
  const [confirmed, setConfirmed] = useState(false);
  const [method, setMethod] = useState<NonNullable<StaffWhatsappRequest["evidenceMethod"]>>("in_person");
  const path = `${base}/clients/${client.id}/preferences/whatsapp`;

  async function send(body: StaffWhatsappRequest) {
    if (await action.run(() => api.put(path, { body }), a.saved)) {
      setConfirmed(false);
      onSaved();
    }
  }

  async function verify(verified: boolean) {
    const body: WhatsappVerificationRequest = { verified, phone: client.whatsappPhone, ...(verified ? { method: proof } : {}) };
    if (await action.run(() => api.put(`${path}/verification`, { body }), a.saved)) {
      setChecked(false);
      onSaved();
    }
  }

  // With the channel off only withdrawal remains.
  if (off && !client.whatsappConsent) return null;
  return (
    <Card>
      <Stack space="3">
        <Heading as="h2" size="xl">{a.clients.whatsapp}{mode === "simulated" ? ` (${t.legal.simulated})` : ""}</Heading>
        <p>
          {client.whatsappConsent ? a.clients.whatsappOn : a.clients.whatsappOff}. {a.clients.verification[client.whatsappVerification] ?? client.whatsappVerification}
        </p>
        {client.whatsappConsent ? (
          <div><Button variant="outline" loading={action.pending} onClick={() => send({ granted: false })}>{a.clients.revokeConsent}</Button></div>
        ) : !off && client.status === "active" && client.whatsappPhone ? (
          <>
            {notice.status === "loading" && <Loading />}
            {notice.status === "error" && <LoadError error={notice.error} onRetry={notice.reload} />}
            {notice.status === "ready" && !notice.data && <Alert>{a.clients.noNotice}</Alert>}
            {notice.data && (
              <>
                <details>
                  <summary>{t.legal.whatsappNotice}</summary>
                  <p className="app-secondary" style={{ whiteSpace: "pre-wrap" }}>{notice.data.content}</p>
                </details>
                <Check label={a.clients.consentConfirm(client.whatsappPhone)} checked={confirmed} onChange={(e) => setConfirmed(e.target.checked)} />
                <SelectField id="evidence" label={a.clients.evidence} value={method} onChange={(e) => setMethod(e.target.value as typeof method)}
                  options={Object.entries(a.clients.evidenceMethods).map(([value, label]) => ({ value, label }))} />
                <div>
                  <Button disabled={!confirmed} loading={action.pending}
                    onClick={() => send({ granted: true, noticeDocumentId: notice.data!.id, phone: client.whatsappPhone, evidenceMethod: method })}>
                    {a.clients.recordConsent}
                  </Button>
                </div>
              </>
            )}
          </>
        ) : null}
        {!off && client.status === "active" && client.whatsappPhone && (
          <>
            <Heading as="h3" size="lg">{a.clients.verifyTitle}</Heading>
            {client.whatsappVerification === "verified" ? (
              <div><Button variant="outline" loading={action.pending} onClick={() => verify(false)}>{a.clients.unverify}</Button></div>
            ) : (
              <>
                <Check label={a.clients.verifyConfirm(client.whatsappPhone)} checked={checked} onChange={(e) => setChecked(e.target.checked)} />
                <SelectField id="verify-method" label={a.clients.verifyMethod} value={proof} onChange={(e) => setProof(e.target.value as typeof proof)}
                  options={Object.entries(a.clients.evidenceMethods).map(([value, label]) => ({ value, label }))} />
                <div><Button disabled={!checked} loading={action.pending} onClick={() => verify(true)}>{a.clients.verify}</Button></div>
              </>
            )}
          </>
        )}
        <ActionResult state={action} />
      </Stack>
    </Card>
  );
}

function Contact({ client, onSaved }: { client: ClientDetail; onSaved: () => void }) {
  const { base, can } = useAdmin();
  const action = useAction();
  const write = can("clients.write.all");

  async function save(input: ClientInput) {
    // The email of a linked account is managed by its owner.
    const body = client.linked ? { ...input, email: undefined } : input;
    if (await action.run(() => api.patch(`${base}/clients/${client.id}`, { body }), a.saved)) onSaved();
  }
  async function archive() {
    if (await action.run(() => api.post(`${base}/clients/${client.id}/archive`), a.saved)) onSaved();
  }

  if (!write) {
    return (
      <Card>
        <dl className="app-summary">
          <dt>{a.clients.email}</dt>
          <dd>{client.email ?? "—"}</dd>
          <dt>{a.clients.phone}</dt>
          <dd>{client.whatsappPhone ?? "—"}</dd>
        </dl>
      </Card>
    );
  }
  return (
    <>
      <Card>
        <Stack space="3">
          <ClientForm client={client} state={action} onSubmit={save} />
          {client.status === "active" && (
            <div>
              <ConfirmButton variant="destructive" label={a.clients.archive} title={a.clients.archiveTitle} description={a.clients.archiveLead}
                pending={action.pending} onConfirm={archive} />
            </div>
          )}
        </Stack>
      </Card>
      <Whatsapp client={client} onSaved={onSaved} />
    </>
  );
}

function History({ id }: { id: string }) {
  const { base, business } = useAdmin();
  return (
    <PagedList<Appointment> id={`client-history:${id}`} path={`${base}/clients/${id}/appointments`} empty={a.clients.historyEmpty}>
      {(items) => (
        <ul className="app-list">
          {items.map((x) => (
            <Card as="li" key={x.id} padding="sm">
              <div className="app-row app-row-between">
                <Link href={`/admin/agenda?cita=${x.id}`}>
                  <time dateTime={x.startAt}>{formatDateTime(x.startAt, business.timezone)}</time>
                </Link>
                <Badge variant="outline">{t.appointments.status[x.status] ?? x.status}</Badge>
              </div>
              <p className="app-secondary">{x.items.map((i) => i.serviceName).join(", ")} · {x.professional.displayName}</p>
            </Card>
          ))}
        </ul>
      )}
    </PagedList>
  );
}

function Notes({ id }: { id: string }) {
  const { base, can, business, membership } = useAdmin();
  const action = useAction();
  const [text, setText] = useState("");
  const [editing, setEditing] = useState<{ id: string; body: string } | null>(null);
  const [revision, setRevision] = useState(0);
  const path = `${base}/clients/${id}/notes`;
  const write = can("clients.notes.write.all", "clients.notes.write.assigned");
  const canChange = (note: ClientNote) => can("clients.notes.write.all") || (write && note.authorMembershipId === membership.membershipId);
  const done = () => setRevision((n) => n + 1);

  async function add(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (await action.run(() => api.post(path, { body: { body: text.trim() } }), a.saved)) {
      setText("");
      done();
    }
  }
  async function save() {
    if (editing && (await action.run(() => api.patch(`${path}/${editing.id}`, { body: { body: editing.body.trim() } }), a.saved))) {
      setEditing(null);
      done();
    }
  }

  return (
    <Stack space="3">
      <p className="app-caption">{a.clients.notesLead}</p>
      {write && (
        <form onSubmit={add}>
          <Stack space="2">
            <TextArea id="new-note" label={a.clients.note} maxLength={4000} required value={text} onChange={(e) => setText(e.target.value)} />
            <div><Button type="submit" disabled={!text.trim()} loading={action.pending}>{a.clients.addNote}</Button></div>
          </Stack>
        </form>
      )}
      <ActionResult state={action} />
      <PagedList<ClientNote> key={revision} id={`notes:${id}:${revision}`} path={path} empty={a.clients.notesEmpty}>
        {(items) => (
          <ul className="app-list">
            {items.map((note) => (
              <Card as="li" key={note.id} padding="sm">
                {editing?.id === note.id ? (
                  <Stack space="2">
                    <TextArea id={`note-${note.id}`} label={a.clients.editNote} maxLength={4000} value={editing.body}
                      onChange={(e) => setEditing({ id: note.id, body: e.target.value })} />
                    <div className="app-row">
                      <Button disabled={!editing.body.trim()} loading={action.pending} onClick={save}>{t.common.save}</Button>
                      <Button variant="outline" onClick={() => setEditing(null)}>{a.cancel}</Button>
                    </div>
                  </Stack>
                ) : (
                  <Stack space="2">
                    <p className="app-secondary" style={{ whiteSpace: "pre-wrap" }}>{note.body}</p>
                    <p className="app-caption">{note.authorName} · <time dateTime={note.createdAt}>{formatDateTime(note.createdAt, business.timezone)}</time></p>
                    {canChange(note) && (
                      <div className="app-row">
                        <Button variant="outline" onClick={() => setEditing({ id: note.id, body: note.body })}>{a.edit}</Button>
                        <ConfirmButton label={a.delete} title={a.clients.deleteNoteTitle} description={a.clients.deleteNoteLead} pending={action.pending}
                          onConfirm={async () => { if (await action.run(() => api.request("DELETE", `${path}/${note.id}`), a.saved)) done(); }} />
                      </div>
                    )}
                  </Stack>
                )}
              </Card>
            ))}
          </ul>
        )}
      </PagedList>
    </Stack>
  );
}

type Tab = "contact" | "history" | "notes";

function Detail({ id }: { id: string }) {
  const { base, can } = useAdmin();
  const [tab, setTab] = useState<Tab>("history");
  const client = useResource(`client:${id}`, () => api.get<ClientDetail>(`${base}/clients/${encodeURIComponent(id)}`));
  const [shown, setShown] = useState(client.data);
  if (client.status === "ready" && client.data !== shown) setShown(client.data);
  if (client.status === "error") return <LoadError error={client.error} onRetry={client.reload} />;
  const data = client.data ?? shown;
  if (!data) return <Loading />;
  const tabs: Tab[] = ["history", ...(can("clients.notes.read.all", "clients.notes.read.assigned") ? (["notes"] as const) : []), "contact"];
  return (
    <>
      <div className="app-row">
        <Heading as="h2" size="2xl">{data.displayName}</Heading>
        <Badge variant="outline">{a.clients.statuses[data.status] ?? data.status}</Badge>
      </div>
      <div className="app-row" role="group" aria-label={a.clients.detail}>
        {tabs.map((value) => (
          <Button key={value} variant={tab === value ? "secondary" : "outline"} aria-pressed={tab === value} onClick={() => setTab(value)}>
            {a.clients.tabs[value]}
          </Button>
        ))}
      </div>
      {tab === "history" && <History id={data.id} />}
      {tab === "notes" && <Notes id={data.id} />}
      {tab === "contact" && <Contact client={data} onSaved={client.reload} />}
    </>
  );
}

export function ClientDetailPage({ id }: { id: string }) {
  return (
    <AdminPage title={a.clients.detail} any={["clients.read.all", "clients.read.assigned"]}>
      <Link href="/admin/clientes">{a.clients.back}</Link>
      <Detail id={id} />
    </AdminPage>
  );
}
