"use client";
import { Badge, Button, Card, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import { type FormEvent, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { api } from "@/lib/api";
import { formatDateTime } from "@/lib/format";
import type { Invitation, Member, Role } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { useResource } from "@/lib/use-resource";
import { Alert, Loading, LoadError } from "../ui";
import { ActionResult, Check, ConfirmButton, PagedList } from "./common";
import { AdminPage, useAdmin } from "./shell";

function RoleChecks({ roles, selected, onChange, legend }: { roles: Role[]; selected: string[]; onChange: (ids: string[]) => void; legend: string }) {
  return (
    <fieldset className="app-fieldset">
      <legend>{legend}</legend>
      <div className="app-row">
        {roles.length === 0 && <p className="app-caption">{a.team.noRoles}</p>}
        {roles.map((r) => (
          <Check key={r.id} label={r.name} checked={selected.includes(r.id)}
            onChange={(e) => onChange(e.target.checked ? [...selected, r.id] : selected.filter((id) => id !== r.id))} />
        ))}
      </div>
    </fieldset>
  );
}

function MemberCard({ member, roles, onSaved }: { member: Member; roles: Role[]; onSaved: () => void }) {
  const { base, membership } = useAdmin();
  const action = useAction();
  const [selected, setSelected] = useState(member.roleIds);
  const manage = membership.owner && !member.owner;
  const path = `${base}/members/${member.id}`;
  const names = roles.filter((r) => member.roleIds.includes(r.id)).map((r) => r.name).join(", ");

  async function setStatus(status: "active" | "suspended") {
    if (await action.run(() => api.patch(`${path}/status`, { body: { status } }), a.saved)) onSaved();
  }

  return (
    <Card as="li" padding="sm">
      <Stack space="2">
        <div className="app-row app-row-between">
          <strong>{member.displayName}</strong>
          <span className="app-row">
            {member.owner && <Badge variant="outline">{a.team.owner}</Badge>}
            <Badge variant="outline">{a.team.status[member.status] ?? member.status}</Badge>
          </span>
        </div>
        {member.email && <p className="app-secondary">{member.email}</p>}
        {names && !manage && <p className="app-caption">{a.team.roles}: {names}</p>}
        {manage && (
          <>
            {roles.length > 0 && <RoleChecks roles={roles} selected={selected} onChange={setSelected} legend={a.team.rolesFor(member.displayName)} />}
            <div className="app-row">
              <Button variant="outline" loading={action.pending} aria-label={`${a.team.saveRoles}: ${member.displayName}`}
                onClick={async () => { if (await action.run(() => api.put(`${path}/roles`, { body: { roleIds: selected } }), a.saved)) onSaved(); }}>
                {a.team.saveRoles}
              </Button>
              {member.status === "suspended" ? (
                <Button variant="outline" disabled={action.pending} onClick={() => setStatus("active")}>{a.team.reactivate}</Button>
              ) : (
                <ConfirmButton variant="destructive" label={a.team.suspend} title={a.team.suspendTitle} description={a.team.suspendLead}
                  disabled={action.pending} onConfirm={() => setStatus("suspended")} />
              )}
            </div>
          </>
        )}
        <ActionResult state={action} />
      </Stack>
    </Card>
  );
}

function Invitations({ roles }: { roles: Role[] }) {
  const { base, business } = useAdmin();
  const action = useAction();
  const [email, setEmail] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [revision, setRevision] = useState(0);

  async function invite(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (await action.run(() => api.post(`${base}/invitations`, { body: { email: email.trim(), roleIds: selected } }), a.team.invited)) {
      setEmail("");
      setSelected([]);
      setRevision((n) => n + 1);
    }
  }

  return (
    <Stack space="3">
      <Heading as="h2" size="xl">{a.team.invitations}</Heading>
      <Card>
        <form onSubmit={invite}>
          <Stack space="3">
            <div className="app-field">
              <Label htmlFor="invite-email">{a.team.inviteEmail}</Label>
              <Input id="invite-email" type="email" required autoComplete="off" value={email} onChange={(e) => setEmail(e.target.value)} />
            </div>
            <RoleChecks roles={roles} selected={selected} onChange={setSelected} legend={a.team.roles} />
            <div><Button type="submit" loading={action.pending}>{a.team.invite}</Button></div>
          </Stack>
        </form>
      </Card>
      <ActionResult state={action} />
      <PagedList<Invitation> key={revision} id={`invitations:${revision}`} path={`${base}/invitations`} empty={a.team.noInvitations}>
        {(items) => (
          <ul className="app-list">
            {items.map((i) => (
              <Card as="li" key={i.id} padding="sm">
                <div className="app-row app-row-between">
                  <span>{i.email}</span>
                  <Badge variant="outline">{a.team.invitationStatus[i.status] ?? i.status}</Badge>
                </div>
                <p className="app-caption">{a.team.expires}: <time dateTime={i.expiresAt}>{formatDateTime(i.expiresAt, business.timezone)}</time></p>
                {i.status === "pending" && (
                  <ConfirmButton label={a.team.revoke} title={a.team.revokeTitle} description={a.team.revokeLead} pending={action.pending}
                    onConfirm={async () => { if (await action.run(() => api.post(`${base}/invitations/${i.id}/revoke`), a.saved)) setRevision((n) => n + 1); }} />
                )}
              </Card>
            ))}
          </ul>
        )}
      </PagedList>
    </Stack>
  );
}

function Team() {
  const { base, membership } = useAdmin();
  // Roles are owner-only reads.
  const roles = useResource(membership.owner ? "roles" : null, () => api.get<Role[]>(`${base}/roles`));
  if (membership.owner && roles.status === "loading") return <Loading />;
  if (membership.owner && roles.status === "error") return <LoadError error={roles.error} onRetry={roles.reload} />;
  const list = roles.data ?? [];
  return (
    <>
      <Heading as="h2" size="xl">{a.team.members}</Heading>
      {!membership.owner && <Alert>{a.team.ownerOnly}</Alert>}
      <PagedList<Member> id="members" path={`${base}/members`} empty={a.team.members}>
        {(items, reload) => (
          <ul className="app-list">
            {items.map((m) => <MemberCard key={m.id} member={m} roles={list} onSaved={reload} />)}
          </ul>
        )}
      </PagedList>
      {membership.owner && <Invitations roles={list} />}
    </>
  );
}

export function TeamPage() {
  return (
    <AdminPage title={a.team.title} any={["team.read", "team.manage"]}>
      <Team />
    </AdminPage>
  );
}
