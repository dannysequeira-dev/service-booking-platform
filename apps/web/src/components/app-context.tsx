"use client";
import { ApiError } from "@booking/api-client";
import { createContext, type ReactNode, useContext } from "react";
import { api } from "@/lib/api";
import type { Me } from "@/lib/types";
import { useResource } from "@/lib/use-resource";

interface AppValue {
  slug: string;
  /** `data` is null for anonymous visitors. */
  session: ReturnType<typeof useResource<Me | null>>;
}

const AppContext = createContext<AppValue | null>(null);

export function AppProvider({ slug, children }: { slug: string; children: ReactNode }) {
  const session = useResource<Me | null>("me", () =>
    api.get<Me>("/auth/me").catch((error: unknown) => {
      if (error instanceof ApiError && error.status === 401) return null;
      throw error;
    }),
  );
  return <AppContext.Provider value={{ slug, session }}>{children}</AppContext.Provider>;
}

export function useApp(): AppValue {
  const value = useContext(AppContext);
  if (!value) throw new Error("AppProvider is missing");
  return value;
}
