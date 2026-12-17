"use client";
import { a } from "@/i18n/admin-es-CR";
import { formatDateTime } from "@/lib/format";
import type { AuditEvent } from "@/lib/types";
import { PagedList } from "./common";
import { AdminPage, useAdmin } from "./shell";

function Events() {
  const { base, business } = useAdmin();
  return (
    <PagedList<AuditEvent> id="audit" path={`${base}/audit`} empty={a.audit.empty}>
      {(items) => (
        <div className="app-table-scroll" role="region" aria-label={a.audit.table} tabIndex={0}>
          <table className="app-table">
            <thead>
              <tr>
                <th scope="col">{a.audit.when}</th>
                <th scope="col">{a.audit.actor}</th>
                <th scope="col">{a.audit.action}</th>
                <th scope="col">{a.audit.entity}</th>
                <th scope="col">{a.audit.details}</th>
              </tr>
            </thead>
            <tbody>
              {items.map((e) => (
                <tr key={e.id}>
                  <td><time dateTime={e.occurredAt}>{formatDateTime(e.occurredAt, business.timezone)}</time></td>
                  <td>{e.actorName ?? a.audit.system}</td>
                  <td>{e.action}</td>
                  <td>{e.entityType}{e.entityId ? ` ${e.entityId.slice(0, 8)}` : ""}</td>
                  <td>
                    <details>
                      <summary>{a.audit.details}</summary>
                      <code>{JSON.stringify(e.metadata)}</code>
                    </details>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </PagedList>
  );
}

export function AuditPage() {
  return (
    <AdminPage title={a.audit.title} any={["audit.read"]}>
      <Events />
    </AdminPage>
  );
}
