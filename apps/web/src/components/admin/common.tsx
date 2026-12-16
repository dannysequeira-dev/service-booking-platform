"use client";
import { ApiError } from "@booking/api-client";
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle, AlertDialogTrigger, Button, Label } from "@neshel-ui/components";
import Link from "next/link";
import { type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes, type TextareaHTMLAttributes, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { api, errorMessage } from "@/lib/api";
import type { Page } from "@/lib/types";
import type { ActionState } from "@/lib/use-action";
import { useResource } from "@/lib/use-resource";
import { fieldMessage } from "../form";
import { Alert, Loading, LoadError } from "../ui";

/** Success or localized failure of a mutation, with field codes and blocking bookings. */
export function ActionResult({ state }: { state: ActionState }) {
  if (state.success) return <Alert tone="success">{state.success}</Alert>;
  if (!state.error) return null;
  const error = state.error instanceof ApiError ? state.error : null;
  return (
    <Alert tone="danger">
      <p>{errorMessage(state.error)}</p>
      {error && error.fieldErrors.length > 0 && (
        <ul>
          {error.fieldErrors.map((f) => (
            <li key={`${f.field}-${f.code}`}>{a.fields[f.field] ?? (t.fields as Record<string, string>)[f.field] ?? f.field}: {fieldMessage(f.code)}</li>
          ))}
        </ul>
      )}
      {error && error.appointmentIds.length > 0 && (
        <>
          <p>{a.affected}</p>
          <ul>
            {error.appointmentIds.map((id, i) => (
              <li key={id}><Link href={`/admin/agenda?cita=${encodeURIComponent(id)}`}>{a.openAppointment(i + 1)}</Link></li>
            ))}
          </ul>
        </>
      )}
    </Alert>
  );
}

export function ConfirmButton({ label, title, description, children, pending, disabled, variant = "outline", onConfirm }: {
  label: string;
  title: string;
  description: string;
  children?: ReactNode;
  pending?: boolean;
  disabled?: boolean;
  variant?: "outline" | "destructive";
  onConfirm: () => void;
}) {
  return (
    <AlertDialog>
      <AlertDialogTrigger asChild>
        <Button variant={variant} loading={pending} disabled={disabled}>{label}</Button>
      </AlertDialogTrigger>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{title}</AlertDialogTitle>
          <AlertDialogDescription>{description}</AlertDialogDescription>
        </AlertDialogHeader>
        {children}
        <AlertDialogFooter>
          <AlertDialogCancel>{a.cancel}</AlertDialogCancel>
          <AlertDialogAction variant={variant === "destructive" ? "destructive" : undefined} onClick={onConfirm}>{label}</AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

export function SelectField({ id, label, options, ...rest }: SelectHTMLAttributes<HTMLSelectElement> & { id: string; label: string; options: { value: string; label: string }[] }) {
  return (
    <div className="app-field">
      <Label htmlFor={id}>{label}</Label>
      <select id={id} className="neshel-input" {...rest}>
        {options.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
      </select>
    </div>
  );
}

export function TextArea({ id, label, hint, ...rest }: TextareaHTMLAttributes<HTMLTextAreaElement> & { id: string; label: string; hint?: string }) {
  return (
    <div className="app-field">
      <Label htmlFor={id}>{label}</Label>
      <textarea id={id} className="neshel-input" aria-describedby={hint ? `${id}-hint` : undefined} {...rest} />
      {hint && <p id={`${id}-hint`} className="app-caption">{hint}</p>}
    </div>
  );
}

export function Check({ label, ...rest }: InputHTMLAttributes<HTMLInputElement> & { label: ReactNode }) {
  return (
    <label className="app-check">
      <input type="checkbox" {...rest} />
      <span>{label}</span>
    </label>
  );
}

/** Cursor-paginated list with loading, empty, error and "load more" states. */
export function PagedList<T>({ id, path, query, empty, children }: {
  id: string;
  path: string;
  query?: Record<string, string | undefined>;
  empty: string;
  children: (items: T[], reload: () => void) => ReactNode;
}) {
  const load = (cursor?: string) => api.get<Page<T>>(path, { query: { ...query, limit: 25, cursor } });
  const first = useResource(`${id}:${JSON.stringify(query ?? {})}`, () => load());
  const [more, setMore] = useState<{ source?: Page<T>; items: T[]; cursor?: string | null; pending?: boolean; error?: string }>({ items: [] });
  // Keep the previous page while a reload is in flight so open editors are not unmounted.
  const [last, setLast] = useState<Page<T> | undefined>(undefined);
  if (first.status === "ready" && first.data !== last) setLast(first.data);

  if (first.status === "error") return <LoadError error={first.error} onRetry={first.reload} />;
  const page = first.data ?? last;
  if (!page) return <Loading />;

  const extra = more.source === page ? more : { items: [] as T[], cursor: page.nextCursor, pending: false, error: undefined };
  const items = [...page.items, ...extra.items];

  async function loadMore(source: Page<T>, cursor: string) {
    setMore({ ...extra, source, pending: true, error: undefined });
    try {
      const next = await load(cursor);
      setMore({ source, items: [...extra.items, ...next.items], cursor: next.nextCursor });
    } catch (error) {
      setMore({ ...extra, source, pending: false, error: errorMessage(error) });
    }
  }

  return (
    <>
      {items.length === 0 ? <Alert>{empty}</Alert> : children(items, first.reload)}
      {extra.error && <Alert tone="danger">{extra.error}</Alert>}
      {extra.cursor && <Button variant="outline" loading={extra.pending} onClick={() => loadMore(page, extra.cursor!)}>{t.common.loadMore}</Button>}
    </>
  );
}
