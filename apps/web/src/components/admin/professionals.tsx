"use client";
import { Badge, Button, Card, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import { type ChangeEvent, type FormEvent, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { fetchAll, fromMinor, toMinor } from "@/lib/admin";
import { api } from "@/lib/api";
import type { AdminProfessional, AdminService, AssignmentRequest, Member, ProfessionalRequest, Specialty } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { useResource } from "@/lib/use-resource";
import { Alert, Avatar, Loading, LoadError } from "../ui";
import { ActionResult, Check, ConfirmButton, SelectField, TextArea } from "./common";
import { AdminPage, useAdmin } from "./shell";

const MAX_PHOTO_BYTES = 5 * 1024 * 1024;
const PHOTO_TYPES = ["image/jpeg", "image/png", "image/webp"];

function ProfileForm({ professional, onSaved }: { professional?: AdminProfessional; onSaved: (id: string) => void }) {
  const { base, can } = useAdmin();
  const action = useAction();
  const [bio, setBio] = useState(professional?.bio ?? "");
  const [published, setPublished] = useState(professional?.publicProfilePublished ?? false);
  const [authorization, setAuthorization] = useState(false);
  const authorized = Boolean(professional?.publicationAuthorizedAt);
  const members = useResource(can("team.read", "team.manage") ? "members" : null, () => fetchAll<Member>(`${base}/members`));
  const [membershipId, setMembershipId] = useState(professional?.membershipId ?? "");

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body: ProfessionalRequest = {
      publicDisplayName: String(new FormData(event.currentTarget).get("publicDisplayName") ?? "").trim(),
      bio,
      publicProfilePublished: published,
      publicationAuthorized: authorization,
      // Omitted when unchanged: the API keeps the current link.
      ...(membershipId ? { membershipId } : {}),
    };
    let id = professional?.id ?? "";
    const ok = await action.run(async () => {
      const saved = professional
        ? await api.patch<AdminProfessional>(`${base}/professionals/${professional.id}`, { body })
        : await api.post<AdminProfessional>(`${base}/professionals`, { body });
      id = saved.id;
    }, a.saved);
    if (ok) onSaved(id);
  }

  return (
    <form onSubmit={submit}>
      <Stack space="3">
        <Heading as="h3" size="lg">{a.professionals.profile}</Heading>
        <div className="app-field">
          <Label htmlFor="publicDisplayName">{a.professionals.displayName}</Label>
          <Input id="publicDisplayName" name="publicDisplayName" required maxLength={120} defaultValue={professional?.publicDisplayName} />
        </div>
        <TextArea id="bio" label={a.professionals.bio} maxLength={2000} value={bio} onChange={(e) => setBio(e.target.value)} hint={a.professionals.bioCount(bio.length)} />
        {members.data && (
          <SelectField id="membershipId" label={a.professionals.member} value={membershipId} onChange={(e) => setMembershipId(e.target.value)}
            options={[{ value: "", label: a.professionals.noMember }, ...members.data.map((m) => ({ value: m.id, label: m.displayName }))]} />
        )}
        {authorized ? (
          <p className="app-caption">{a.professionals.authorized}</p>
        ) : (
          <Check label={a.professionals.authorization} checked={authorization}
            onChange={(e) => { setAuthorization(e.target.checked); if (!e.target.checked) setPublished(false); }} />
        )}
        <Check label={a.professionals.publish} checked={published} disabled={!authorized && !authorization} onChange={(e) => setPublished(e.target.checked)} />
        <ActionResult state={action} />
        <div><Button type="submit" loading={action.pending}>{t.common.save}</Button></div>
      </Stack>
    </form>
  );
}

function PhotoEditor({ professional, onSaved }: { professional: AdminProfessional; onSaved: () => void }) {
  const { base } = useAdmin();
  const action = useAction();
  const [file, setFile] = useState<File | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [consent, setConsent] = useState(false);
  const [invalid, setInvalid] = useState(false);
  const path = `${base}/professionals/${professional.id}/photo`;

  function choose(event: ChangeEvent<HTMLInputElement>) {
    const chosen = event.target.files?.[0];
    const ok = chosen && PHOTO_TYPES.includes(chosen.type) && chosen.size <= MAX_PHOTO_BYTES;
    setInvalid(Boolean(chosen && !ok));
    setFile(ok ? chosen : null);
    setPreview(null);
    if (!ok) return;
    // data: URL, allowed by the image CSP.
    const reader = new FileReader();
    reader.onload = () => setPreview(String(reader.result));
    reader.readAsDataURL(chosen);
  }

  async function upload(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!file || !consent) return;
    const form = event.currentTarget;
    const body = new FormData();
    body.set("photoConsent", "true");
    body.set("file", file);
    if (await action.run(() => api.post(path, { body }), a.professionals.uploaded)) {
      form.reset();
      setFile(null);
      setPreview(null);
      setConsent(false);
      onSaved();
    }
  }

  async function remove() {
    if (await action.run(() => api.request("DELETE", path), a.saved)) onSaved();
  }

  return (
    <form onSubmit={upload}>
      <Stack space="3">
        <Heading as="h3" size="lg">{a.professionals.photo}</Heading>
        <div className="app-row">
          <Avatar name={professional.publicDisplayName} photoUrl={professional.photoUrl} />
          {preview && (
            // eslint-disable-next-line @next/next/no-img-element -- local preview of the chosen file
            <img className="app-avatar" src={preview} alt={a.professionals.photoPreview} width={64} height={64} />
          )}
          <p className="app-caption">{professional.hasPhoto ? a.professionals.photoStored : a.professionals.noPhoto}</p>
        </div>
        <div className="app-field">
          <Label htmlFor="photo">{a.professionals.photoFile}</Label>
          <input id="photo" type="file" className="neshel-input" accept={PHOTO_TYPES.join(",")} onChange={choose}
            aria-describedby="photo-hint" aria-invalid={invalid} />
          <p id="photo-hint" className="app-caption">{a.professionals.photoHint}</p>
        </div>
        {invalid && <Alert tone="danger">{a.professionals.photoInvalid}</Alert>}
        <Check label={a.professionals.photoConsent} checked={consent} onChange={(e) => setConsent(e.target.checked)} />
        <ActionResult state={action} />
        <div className="app-row">
          <Button type="submit" disabled={!file || !consent} loading={action.pending}>{a.professionals.upload}</Button>
          {professional.hasPhoto && (
            <ConfirmButton label={a.professionals.removePhoto} title={a.professionals.removePhotoTitle} description={a.professionals.removePhotoLead}
              pending={action.pending} onConfirm={remove} />
          )}
        </div>
      </Stack>
    </form>
  );
}

function SpecialtiesEditor({ professional, onSaved }: { professional: AdminProfessional; onSaved: () => void }) {
  const { base } = useAdmin();
  const action = useAction();
  const list = useResource("specialties", () => fetchAll<Specialty>(`${base}/specialties`));
  const [selected, setSelected] = useState(professional.specialtyIds);
  const [name, setName] = useState("");

  async function save() {
    if (await action.run(() => api.put(`${base}/professionals/${professional.id}/specialties`, { body: { specialtyIds: selected } }), a.saved)) onSaved();
  }

  async function add(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const ok = await action.run(async () => {
      const created = await api.post<Specialty>(`${base}/specialties`, { body: { name: name.trim() } });
      setSelected((ids) => [...ids, created.id]);
    });
    if (ok) {
      setName("");
      list.reload();
    }
  }

  return (
    <Stack space="3">
      <Heading as="h3" size="lg">{a.professionals.specialties}</Heading>
      {list.status === "loading" && <Loading />}
      {list.status === "error" && <LoadError error={list.error} onRetry={list.reload} />}
      {list.status === "ready" && (
        <fieldset className="app-fieldset app-row">
          <legend className="neshel-visually-hidden">{a.professionals.specialties}</legend>
          {list.data.filter((s) => s.active || selected.includes(s.id)).map((s) => (
            <Check key={s.id} label={s.name} checked={selected.includes(s.id)}
              onChange={(e) => setSelected((ids) => (e.target.checked ? [...ids, s.id] : ids.filter((id) => id !== s.id)))} />
          ))}
        </fieldset>
      )}
      <form onSubmit={add} className="app-row" style={{ alignItems: "end" }}>
        <div className="app-field">
          <Label htmlFor="specialty">{a.professionals.newSpecialty}</Label>
          <Input id="specialty" value={name} maxLength={80} onChange={(e) => setName(e.target.value)} />
        </div>
        <Button type="submit" variant="outline" disabled={!name.trim()}>{a.add}</Button>
      </form>
      <ActionResult state={action} />
      <div><Button onClick={save} loading={action.pending}>{a.professionals.saveSpecialties}</Button></div>
    </Stack>
  );
}

interface Row {
  offers: boolean;
  minutes: string;
  price: string;
}

function DurationMatrix({ professional, services, onSaved }: { professional: AdminProfessional; services: AdminService[]; onSaved: () => void }) {
  const { base, business } = useAdmin();
  const action = useAction();
  const [invalid, setInvalid] = useState(false);
  const [rows, setRows] = useState<Record<string, Row>>(() =>
    Object.fromEntries(
      services.map((s) => {
        const current = professional.services.find((x) => x.serviceId === s.id);
        return [s.id, {
          offers: current?.active ?? false,
          minutes: String(current?.durationMinutes ?? s.defaultDurationMinutes ?? ""),
          price: fromMinor(current?.priceMinor, business.currency),
        }];
      }),
    ),
  );
  const set = (id: string, patch: Partial<Row>) => setRows((all) => ({ ...all, [id]: { ...all[id]!, ...patch } }));
  const validMinutes = (value: string) => Number.isInteger(Number(value)) && Number(value) >= 1 && Number(value) <= 1440;

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const bad = Object.values(rows).some((r) => r.offers && !validMinutes(r.minutes));
    setInvalid(bad);
    if (bad) return;
    const body: AssignmentRequest[] = services.flatMap((s) => {
      const row = rows[s.id]!;
      const current = professional.services.find((x) => x.serviceId === s.id);
      if (!row.offers && !current) return [];
      const priceMinor = toMinor(row.price, business.currency);
      return [{
        serviceId: s.id,
        active: row.offers,
        durationMinutes: validMinutes(row.minutes) ? Number(row.minutes) : current!.durationMinutes,
        priceMinor,
        currency: priceMinor === null ? null : business.currency,
      }];
    });
    if (await action.run(() => api.put(`${base}/professionals/${professional.id}/services`, { body }), a.saved)) onSaved();
  }

  return (
    <form onSubmit={submit} noValidate>
      <Stack space="2">
        <Heading as="h3" size="lg">{a.professionals.matrix}</Heading>
        <p className="app-secondary">{a.professionals.matrixLead}</p>
        {services.length === 0 && <Alert>{a.services.empty}</Alert>}
        {services.map((s) => {
          const row = rows[s.id]!;
          const bad = invalid && row.offers && !validMinutes(row.minutes);
          return (
            <div key={s.id} className="app-matrix-row">
              <Check label={a.professionals.offers(s.name)} checked={row.offers} disabled={!s.active && !row.offers}
                onChange={(e) => set(s.id, { offers: e.target.checked })} />
              <div className="app-field">
                <Label htmlFor={`min-${s.id}`}>{a.professionals.minutes(s.name)}</Label>
                <Input id={`min-${s.id}`} type="number" min={1} max={1440} disabled={!row.offers} invalid={bad}
                  value={row.minutes} onChange={(e) => set(s.id, { minutes: e.target.value })} />
              </div>
              <div className="app-field">
                <Label htmlFor={`price-${s.id}`}>{a.professionals.price(business.currency)}</Label>
                <Input id={`price-${s.id}`} inputMode="decimal" disabled={!row.offers} value={row.price} onChange={(e) => set(s.id, { price: e.target.value })} />
              </div>
            </div>
          );
        })}
        {invalid && <Alert tone="danger">{a.professionals.minutesRequired}</Alert>}
        <ActionResult state={action} />
        <div><Button type="submit" loading={action.pending} disabled={services.length === 0}>{a.professionals.saveMatrix}</Button></div>
      </Stack>
    </form>
  );
}

function Professionals() {
  const { base, can } = useAdmin();
  const [selected, setSelected] = useState<string | null>(null);
  const action = useAction();
  const write = can("catalog.write");
  const data = useResource("professionals-editor", async () => {
    const [professionals, services] = await Promise.all([
      fetchAll<AdminProfessional>(`${base}/professionals`),
      fetchAll<AdminService>(`${base}/services`),
    ]);
    return { professionals, services };
  });
  // Keep the editor mounted (and its result message) while the list reloads.
  const [shown, setShown] = useState(data.data);
  if (data.status === "ready" && data.data !== shown) setShown(data.data);

  if (data.status === "error") return <LoadError error={data.error} onRetry={data.reload} />;
  const current = data.data ?? shown;
  if (!current) return <Loading />;
  const professional = current.professionals.find((p) => p.id === selected);

  async function deactivate(id: string) {
    if (await action.run(() => api.post(`${base}/professionals/${id}/deactivate`), a.saved)) data.reload();
  }
  async function activate(id: string) {
    if (await action.run(() => api.patch(`${base}/professionals/${id}`, { body: { active: true } }), a.saved)) data.reload();
  }

  return (
    <>
      {write && <div><Button onClick={() => { setSelected("new"); action.clear(); }}>{a.professionals.create}</Button></div>}
      <ActionResult state={action} />
      {current.professionals.length === 0 && <Alert>{a.professionals.empty}</Alert>}
      <ul className="app-list">
        {current.professionals.map((p) => (
          <Card as="li" key={p.id} padding="sm">
            <div className="app-row app-row-between">
              <div className="app-row">
                <Avatar name={p.publicDisplayName} photoUrl={p.photoUrl} />
                <strong>{p.publicDisplayName}</strong>
                <Badge variant="outline">{p.publicProfilePublished ? a.professionals.published : a.professionals.unpublished}</Badge>
                {!p.active && <Badge variant="outline">{a.inactive}</Badge>}
              </div>
              {write && (
                <div className="app-row">
                  <Button variant="outline" aria-expanded={selected === p.id} aria-label={`${a.edit} ${p.publicDisplayName}`}
                    onClick={() => { setSelected(selected === p.id ? null : p.id); action.clear(); }}>{a.edit}</Button>
                  {p.active ? (
                    <ConfirmButton label={a.deactivate} title={a.professionals.deactivateTitle} description={a.professionals.deactivateLead}
                      disabled={action.pending} onConfirm={() => deactivate(p.id)} />
                  ) : (
                    <Button variant="outline" disabled={action.pending} onClick={() => activate(p.id)}>{a.activate}</Button>
                  )}
                </div>
              )}
            </div>
          </Card>
        ))}
      </ul>
      {write && selected && (selected === "new" || professional) && (
        <Card>
          <Stack space="6">
            <Heading as="h2" size="xl">{professional?.publicDisplayName ?? a.professionals.create}</Heading>
            <ProfileForm key={`profile-${selected}`} professional={professional}
              onSaved={(id) => { setSelected(id); data.reload(); }} />
            {professional && (
              <>
                <PhotoEditor key={`photo-${professional.id}`} professional={professional} onSaved={data.reload} />
                <SpecialtiesEditor key={`spec-${professional.id}`} professional={professional} onSaved={data.reload} />
                <DurationMatrix key={`matrix-${professional.id}`} professional={professional} services={current.services} onSaved={data.reload} />
              </>
            )}
            <div><Button variant="outline" onClick={() => setSelected(null)}>{a.close}</Button></div>
          </Stack>
        </Card>
      )}
    </>
  );
}

export function ProfessionalsPage() {
  return (
    <AdminPage title={a.professionals.title} any={["catalog.read"]}>
      <Professionals />
    </AdminPage>
  );
}
