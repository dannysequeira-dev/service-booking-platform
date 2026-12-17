"use client";
import { useCallback, useEffect, useState } from "react";

export type Resource<T> =
  | { status: "loading"; data?: undefined; error?: undefined }
  | { status: "ready"; data: T; error?: undefined }
  | { status: "error"; data?: undefined; error: unknown };

/** Loads when `key` changes; `null` key stays idle. Stale responses are discarded. */
export function useResource<T>(key: string | null, load: () => Promise<T>): Resource<T> & { reload: () => void } {
  const [version, setVersion] = useState(0);
  const [result, setResult] = useState<{ id: string; value: Resource<T> } | null>(null);
  const id = key === null ? null : `${version}:${key}`;

  useEffect(() => {
    if (id === null) return;
    let live = true;
    load().then(
      (data) => live && setResult({ id, value: { status: "ready", data } }),
      (error: unknown) => live && setResult({ id, value: { status: "error", error } }),
    );
    return () => {
      live = false;
    };
    // `load` is intentionally excluded: `key` identifies the request.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  const reload = useCallback(() => setVersion((v) => v + 1), []);
  const value: Resource<T> = result && result.id === id ? result.value : { status: "loading" };
  return { ...value, reload };
}
