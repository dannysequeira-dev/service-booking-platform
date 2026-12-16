export const MAX_SERVICES = 10;

export type Step = "services" | "professional" | "time" | "confirm";
export const STEPS: Step[] = ["services", "professional", "time", "confirm"];

export interface Draft {
  step: Step;
  /** Ordered as the customer picked them; the server preserves this order. */
  serviceIds: string[];
  professionalId: string | null;
  date: string | null;
  startAt: string | null;
}

export const emptyDraft: Draft = { step: "services", serviceIds: [], professionalId: null, date: null, startAt: null };

export type DraftAction =
  | { type: "toggleService"; id: string }
  | { type: "professional"; id: string }
  | { type: "date"; date: string }
  | { type: "slot"; startAt: string }
  | { type: "goto"; step: Step }
  | { type: "slotLost" }
  | { type: "restore"; draft: Draft };

/** Changing services clears professional and slot; changing professional or date clears the slot. */
export function draftReducer(draft: Draft, action: DraftAction): Draft {
  switch (action.type) {
    case "toggleService": {
      const has = draft.serviceIds.includes(action.id);
      if (!has && draft.serviceIds.length >= MAX_SERVICES) return draft;
      const serviceIds = has ? draft.serviceIds.filter((id) => id !== action.id) : [...draft.serviceIds, action.id];
      return { ...draft, serviceIds, professionalId: null, startAt: null };
    }
    case "professional":
      return action.id === draft.professionalId ? draft : { ...draft, professionalId: action.id, startAt: null };
    case "date":
      return { ...draft, date: action.date, startAt: null };
    case "slot":
      return { ...draft, startAt: action.startAt };
    case "goto":
      return { ...draft, step: reachableStep(draft, action.step) };
    case "slotLost":
      return { ...draft, step: "time", startAt: null };
    case "restore":
      return { ...action.draft, step: reachableStep(action.draft, action.draft.step) };
  }
}

export function reachableStep(draft: Draft, wanted: Step): Step {
  if (wanted === "services" || draft.serviceIds.length === 0) return "services";
  if (wanted === "professional" || !draft.professionalId) return "professional";
  if (wanted === "time" || !draft.startAt) return "time";
  return "confirm";
}

const DRAFT_KEY = "booking-draft-v1";

type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;

/** Only IDs and times are persisted: never contact data or secrets. */
export function saveDraft(store: Store, draft: Draft): void {
  const { step, serviceIds, professionalId, date, startAt } = draft;
  store.setItem(DRAFT_KEY, JSON.stringify({ step, serviceIds, professionalId, date, startAt }));
}

export function loadDraft(store: Store): Draft | null {
  try {
    const raw = JSON.parse(store.getItem(DRAFT_KEY) ?? "null") as Partial<Draft> | null;
    const text = (v: unknown) => (typeof v === "string" ? v : null);
    if (!raw || !Array.isArray(raw.serviceIds) || !raw.serviceIds.every((id) => typeof id === "string")) return null;
    return {
      step: STEPS.includes(raw.step as Step) ? (raw.step as Step) : "services",
      serviceIds: [...new Set(raw.serviceIds)].slice(0, MAX_SERVICES),
      professionalId: text(raw.professionalId),
      date: text(raw.date),
      startAt: text(raw.startAt),
    };
  } catch {
    return null;
  }
}

export function clearDraft(store: Store): void {
  store.removeItem(DRAFT_KEY);
}

/**
 * One Idempotency-Key per intent: retries of the same request reuse the key, any change to the
 * request (slot, quote, version, ...) is a new intent with a new key.
 */
export function createIntentKeys(generate: () => string = () => crypto.randomUUID()) {
  let signature: string | null = null;
  let key = "";
  return {
    keyFor(intent: unknown): string {
      const next = JSON.stringify(intent);
      if (next !== signature) {
        signature = next;
        key = generate();
      }
      return key;
    },
    reset() {
      signature = null;
    },
  };
}
