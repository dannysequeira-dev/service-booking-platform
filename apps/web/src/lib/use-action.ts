"use client";
import { useRef, useState } from "react";

export interface ActionState {
  pending: boolean;
  error?: unknown;
  success?: string;
}

/** One mutation at a time: pending, localized failure or confirmed success. Never optimistic. */
export function useAction() {
  const [state, setState] = useState<ActionState>({ pending: false });
  const busy = useRef(false);

  async function run(action: () => Promise<unknown>, success?: string): Promise<boolean> {
    if (busy.current) return false;
    busy.current = true;
    setState({ pending: true });
    try {
      await action();
      setState({ pending: false, success });
      return true;
    } catch (error) {
      setState({ pending: false, error });
      return false;
    } finally {
      busy.current = false;
    }
  }

  return { ...state, run, clear: () => setState({ pending: false }) };
}
