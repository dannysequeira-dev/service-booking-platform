import { admin, mutationHeaders, ok, pub } from "../lib/api.ts";
import { env } from "../lib/env.ts";
import { png } from "../lib/png.ts";
import { recreateApi } from "../lib/stack.ts";
import { expect, test } from "../lib/test.ts";

test("a professional photo survives a brand new api container", async ({ catalog, ownerApi, request }) => {
  test.skip(test.info().project.name !== "desktop", "server side; once is enough");
  test.skip(env.composeProject === "service-booking", "never recreates the development stack");
  await ok(ownerApi.post(`/api/v1${admin}/professionals/${catalog.sole.id}/photo`, {
    headers: await mutationHeaders(ownerApi),
    multipart: { photoConsent: "true", file: { name: "synthetic.png", mimeType: "image/png", buffer: png() } },
  }));
  const list = await ok<{ id: string; photoUrl: string }[]>(
    request.get(`/api/v1${pub}/professionals?serviceIds=${catalog.services[1]!.id}`));
  const url = list.find((p) => p.id === catalog.sole.id)!.photoUrl;
  const before = await (await request.get(url)).body();

  const recreated = recreateApi();
  expect(recreated.status, recreated.output).toBe(0);
  // The gateway re-resolves the new container within its DNS validity window.
  await expect.poll(async () => (await request.get("/api/v1/health/ready")).status(), { timeout: 60_000 }).toBe(200);
  const after = await request.get(url);
  expect(after.status()).toBe(200);
  expect((await after.body()).equals(before), "same bytes").toBe(true);
});
