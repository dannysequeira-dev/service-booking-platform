"use client";
import { Badge, Button, Card, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import { type FormEvent, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import { formatDateTime } from "@/lib/format";
import type { AdminDocument, DocumentDraft, LegalKind } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { ActionResult, ConfirmButton, PagedList, SelectField, TextArea } from "./common";
import { AdminPage, useAdmin } from "./shell";

const KINDS: LegalKind[] = ["terms", "privacy", "cookies", "whatsapp_notice"];

function LegalCard({ document, onChanged }: { document: AdminDocument; onChanged: () => void }) {
  const { base, business } = useAdmin();
  const action = useAction();
  const [content, setContent] = useState(document.content);
  const [effectiveAt, setEffectiveAt] = useState("");
  const path = `${base}/legal/documents/${document.id}`;
  const title = `${t.legal.titles[document.kind as LegalKind] ?? document.kind}, ${a.legal.version(document.version)} (${document.locale})`;
  const dirty = content !== document.content;

  async function save() {
    if (await action.run(() => api.put(path, { body: { content } }), a.saved)) onChanged();
  }
  async function publish() {
    const body = { effectiveAt: effectiveAt ? new Date(effectiveAt).toISOString() : null };
    if (await action.run(() => api.post(`${path}/publish`, { body }), a.legal.published)) onChanged();
  }

  return (
    <Card as="li" padding="sm">
      <Stack space="3">
        <div className="app-row app-row-between">
          <Heading as="h2" size="lg">{title}</Heading>
          <Badge variant="outline">{a.legal.status[document.status] ?? document.status}</Badge>
        </div>
        {document.effectiveAt && (
          <p className="app-caption">{a.legal.effective} <time dateTime={document.effectiveAt}>{formatDateTime(document.effectiveAt, business.timezone)}</time></p>
        )}
        {document.status === "draft" ? (
          <details>
            <summary>{a.legal.edit}</summary>
            <Stack space="3">
              <TextArea id={`content-${document.id}`} label={`${a.legal.content}: ${title}`} hint={a.legal.contentHint} rows={12} value={content} onChange={(e) => setContent(e.target.value)} />
              <div className="app-field">
                <Label htmlFor={`effective-${document.id}`}>{a.legal.effectiveAt}</Label>
                <Input id={`effective-${document.id}`} type="datetime-local" value={effectiveAt} onChange={(e) => setEffectiveAt(e.target.value)} />
              </div>
              <div className="app-row">
                <Button variant="outline" disabled={!dirty || !content.trim()} loading={action.pending} onClick={save}>{a.legal.saveDraft}</Button>
                {/* Unsaved edits must be stored first: publishing sends the stored text. */}
                <ConfirmButton label={a.legal.publish} title={a.legal.publishTitle} description={a.legal.publishLead} disabled={dirty} pending={action.pending} onConfirm={publish} />
              </div>
            </Stack>
          </details>
        ) : (
          <details>
            <summary>{a.legal.view}</summary>
            <p className="app-secondary" style={{ whiteSpace: "pre-wrap" }}>{document.content}</p>
          </details>
        )}
        <ActionResult state={action} />
      </Stack>
    </Card>
  );
}

function Documents() {
  const { base } = useAdmin();
  const action = useAction();
  const [kind, setKind] = useState<LegalKind>("terms");
  const [content, setContent] = useState("");
  const [revision, setRevision] = useState(0);
  const path = `${base}/legal/documents`;

  async function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body: DocumentDraft = { kind, locale: "es-CR", content };
    if (await action.run(() => api.post(path, { body }), a.saved)) {
      setContent("");
      setRevision((n) => n + 1);
    }
  }

  return (
    <>
      <Card>
        <form onSubmit={create}>
          <Stack space="3">
            <Heading as="h2" size="xl">{a.legal.newDraft}</Heading>
            <SelectField id="legal-kind" label={a.legal.kind} value={kind} onChange={(e) => setKind(e.target.value as LegalKind)}
              options={KINDS.map((value) => ({ value, label: t.legal.titles[value] }))} />
            <TextArea id="legal-content" label={a.legal.content} hint={a.legal.contentHint} rows={8} required value={content} onChange={(e) => setContent(e.target.value)} />
            <div><Button type="submit" disabled={!content.trim()} loading={action.pending}>{a.legal.createDraft}</Button></div>
            <ActionResult state={action} />
          </Stack>
        </form>
      </Card>
      <PagedList<AdminDocument> key={revision} id={`legal:${revision}`} path={path} empty={a.legal.empty}>
        {(items, reload) => (
          <ul className="app-list app-plain">
            {items.map((d) => <LegalCard key={d.id} document={d} onChanged={reload} />)}
          </ul>
        )}
      </PagedList>
    </>
  );
}

export function LegalAdminPage() {
  return (
    <AdminPage title={a.legal.title} any={["legal.publish"]}>
      <Documents />
    </AdminPage>
  );
}
