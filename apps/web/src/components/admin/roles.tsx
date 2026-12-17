"use client";
import { Badge, Button, Card, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import { type FormEvent, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import type { PermissionInfo, Role } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { useResource } from "@/lib/use-resource";
import { Alert, Loading, LoadError } from "../ui";
import { ActionResult, Check, ConfirmButton } from "./common";
import { AdminPage, useAdmin } from "./shell";

function RoleForm({ role, permissions, onSaved, onClose }: { role?: Role; permissions: PermissionInfo[]; onSaved: () => void; onClose: () => void }) {
  const { base } = useAdmin();
  const action = useAction();
  const [name, setName] = useState(role?.name ?? "");
  const [description, setDescription] = useState(role?.description ?? "");
  const [selected, setSelected] = useState(role?.permissions ?? []);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = { name: name.trim(), description: description.trim(), permissions: selected };
    const ok = await action.run(() => (role ? api.patch(`${base}/roles/${role.id}`, { body }) : api.post(`${base}/roles`, { body })), a.saved);
    if (ok) onSaved();
  }

  return (
    <Card>
      <form onSubmit={submit}>
        <Stack space="3">
          <Heading as="h2" size="xl">{role ? a.roles.edit : a.roles.create}</Heading>
          <div className="app-field">
            <Label htmlFor="role-name">{a.name}</Label>
            <Input id="role-name" required maxLength={80} autoFocus value={name} onChange={(e) => setName(e.target.value)} />
          </div>
          <div className="app-field">
            <Label htmlFor="role-description">{a.description}</Label>
            <Input id="role-description" maxLength={500} value={description} onChange={(e) => setDescription(e.target.value)} />
          </div>
          <fieldset className="app-fieldset">
            <legend><strong>{a.roles.permissions}</strong></legend>
            {permissions.map((p) => (
              <Check key={p.key} disabled={p.ownerOnly} checked={!p.ownerOnly && selected.includes(p.key)}
                label={<>{p.description} <span className="app-caption">({p.key}){p.ownerOnly ? ` · ${a.roles.ownerOnly}` : ""}</span></>}
                onChange={(e) => setSelected((keys) => (e.target.checked ? [...keys, p.key] : keys.filter((k) => k !== p.key)))} />
            ))}
          </fieldset>
          <ActionResult state={action} />
          <div className="app-row">
            <Button type="submit" loading={action.pending}>{t.common.save}</Button>
            <Button type="button" variant="outline" onClick={onClose}>{a.close}</Button>
          </div>
        </Stack>
      </form>
    </Card>
  );
}

function Roles() {
  const { base, membership } = useAdmin();
  const action = useAction();
  const [editing, setEditing] = useState<Role | "new" | null>(null);
  const data = useResource(membership.owner ? "roles-matrix" : null, async () => {
    const [roles, permissions] = await Promise.all([api.get<Role[]>(`${base}/roles`), api.get<PermissionInfo[]>(`${base}/permissions`)]);
    return { roles, permissions };
  });
  const [shown, setShown] = useState(data.data);
  if (data.status === "ready" && data.data !== shown) setShown(data.data);
  if (!membership.owner) return <Alert tone="warning">{a.noPermission}</Alert>;
  if (data.status === "error") return <LoadError error={data.error} onRetry={data.reload} />;
  const current = data.data ?? shown;
  if (!current) return <Loading />;

  return (
    <>
      {!editing && <div><Button onClick={() => setEditing("new")}>{a.roles.create}</Button></div>}
      {editing && (
        <RoleForm key={editing === "new" ? "new" : editing.id} role={editing === "new" ? undefined : editing} permissions={current.permissions}
          onClose={() => setEditing(null)} onSaved={() => { data.reload(); if (editing === "new") setEditing(null); }} />
      )}
      <ActionResult state={action} />
      {current.roles.length === 0 && <Alert>{a.roles.empty}</Alert>}
      <ul className="app-list">
        {current.roles.map((r) => (
          <Card as="li" key={r.id} padding="sm">
            <div className="app-row app-row-between">
              <strong>{r.name}</strong>
              {r.protected && <Badge variant="outline">{a.roles.protected}</Badge>}
            </div>
            {r.description && <p className="app-secondary">{r.description}</p>}
            <p className="app-caption">{a.roles.count(r.permissions.length)}</p>
            {!r.protected && (
              <div className="app-row">
                <Button variant="outline" aria-label={`${a.edit} ${r.name}`} onClick={() => setEditing(r)}>{a.edit}</Button>
                <ConfirmButton variant="destructive" label={a.delete} title={a.roles.deleteTitle} description={a.roles.deleteLead} pending={action.pending}
                  onConfirm={async () => { if (await action.run(() => api.request("DELETE", `${base}/roles/${r.id}`), a.saved)) data.reload(); }} />
              </div>
            )}
          </Card>
        ))}
      </ul>
    </>
  );
}

export function RolesPage() {
  return (
    <AdminPage title={a.roles.title} any={["roles.manage"]}>
      <Roles />
    </AdminPage>
  );
}
