import { describe, expect, it } from "vitest";
import { clearDraft, createIntentKeys, draftReducer, emptyDraft, loadDraft, MAX_SERVICES, reachableStep, saveDraft, type Draft } from "./booking";

const full: Draft = { step: "confirm", serviceIds: ["a", "b"], professionalId: "p", date: "2026-12-18", startAt: "2026-12-18T15:00:00Z" };

function memoryStore() {
  const data = new Map<string, string>();
  return {
    data,
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
    removeItem: (k: string) => void data.delete(k),
  };
}

describe("draft", () => {
  it("keeps the order services were picked and clears professional and slot on change", () => {
    const next = draftReducer(full, { type: "toggleService", id: "c" });
    expect(next.serviceIds).toEqual(["a", "b", "c"]);
    expect(next.professionalId).toBeNull();
    expect(next.startAt).toBeNull();
    expect(draftReducer(next, { type: "toggleService", id: "a" }).serviceIds).toEqual(["b", "c"]);
  });

  it("caps the bundle size", () => {
    let draft = emptyDraft;
    for (let i = 0; i <= MAX_SERVICES; i++) draft = draftReducer(draft, { type: "toggleService", id: String(i) });
    expect(draft.serviceIds).toHaveLength(MAX_SERVICES);
  });

  it("clears the slot when professional or date changes, but not on reselecting", () => {
    expect(draftReducer(full, { type: "professional", id: "q" }).startAt).toBeNull();
    expect(draftReducer(full, { type: "professional", id: "p" }).startAt).toBe(full.startAt);
    expect(draftReducer(full, { type: "date", date: "2026-12-19" }).startAt).toBeNull();
  });

  it("returns to the time step when the slot is lost", () => {
    const next = draftReducer(full, { type: "slotLost" });
    expect(next).toMatchObject({ step: "time", startAt: null, serviceIds: ["a", "b"], professionalId: "p" });
  });

  it("never reaches a step whose prerequisites are missing", () => {
    expect(reachableStep(emptyDraft, "confirm")).toBe("services");
    expect(reachableStep({ ...full, professionalId: null }, "confirm")).toBe("professional");
    expect(reachableStep({ ...full, startAt: null }, "confirm")).toBe("time");
    expect(reachableStep(full, "confirm")).toBe("confirm");
  });

  it("persists only ids and times, and ignores corrupt storage", () => {
    const store = memoryStore();
    saveDraft(store, { ...full, email: "x@example.test" } as Draft);
    expect([...store.data.values()][0]).not.toContain("email");
    expect(loadDraft(store)).toEqual(full);
    clearDraft(store);
    expect(loadDraft(store)).toBeNull();
    store.setItem("booking-draft-v1", "{not json");
    expect(loadDraft(store)).toBeNull();
    store.setItem("booking-draft-v1", JSON.stringify({ serviceIds: [1] }));
    expect(loadDraft(store)).toBeNull();
  });
});

describe("idempotency keys", () => {
  it("reuses the key for retries and changes it for a new intent", () => {
    let n = 0;
    const keys = createIntentKeys(() => `key-${++n}`);
    const first = keys.keyFor({ startAt: "1", quote: "q1" });
    expect(keys.keyFor({ startAt: "1", quote: "q1" })).toBe(first);
    expect(keys.keyFor({ startAt: "1", quote: "q2" })).not.toBe(first);
    const second = keys.keyFor({ startAt: "2" });
    keys.reset();
    expect(keys.keyFor({ startAt: "2" })).not.toBe(second);
  });
});
