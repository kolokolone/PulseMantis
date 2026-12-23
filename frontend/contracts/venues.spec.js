import { test, expect } from "@playwright/test";
import Ajv from "ajv";
import net from "node:net";
import nodeCrypto from "node:crypto";
const origin = "http://127.0.0.1:18440";
const base = "/api/v1/";
const agent = "http://127.0.0.1:18441/api/v1/";

function wsFrame(text) {
  const payload = Buffer.from(text);
  const mask = nodeCrypto.randomBytes(4);
  let header;
  if (payload.length < 126) {
    header = Buffer.from([0x81, 0x80 | payload.length]);
  } else {
    header = Buffer.alloc(4);
    header[0] = 0x81;
    header[1] = 0x80 | 126;
    header.writeUInt16BE(payload.length, 2);
  }
  const body = Buffer.alloc(payload.length);
  for (let i = 0; i < payload.length; i++) body[i] = payload[i] ^ mask[i % 4];
  return Buffer.concat([header, mask, body]);
}

function openAgentSocket(port, path, token) {
  return new Promise((resolve, reject) => {
    const socket = net.connect(port, "127.0.0.1");
    let buffer = Buffer.alloc(0);
    let upgraded = false;
    let settled = false;
    let closed = false;
    const frames = [];
    const frameWaiters = [];
    const closeWaiters = [];
    const api = {
      status: 0,
      send(value) {
        socket.write(wsFrame(JSON.stringify(value)));
      },
      next(predicate, timeout = 8000) {
        return new Promise((res, rej) => {
          const index = frames.findIndex(predicate);
          if (index >= 0) return res(frames.splice(index, 1)[0]);
          const waiter = { predicate, res, rej };
          waiter.timer = setTimeout(() => {
            const at = frameWaiters.indexOf(waiter);
            if (at >= 0) frameWaiters.splice(at, 1);
            rej(new Error("WebSocket frame timeout"));
          }, timeout);
          frameWaiters.push(waiter);
        });
      },
      closed(timeout = 9000) {
        return new Promise((res, rej) => {
          if (closed) return res();
          const waiter = { res };
          waiter.timer = setTimeout(() => {
            const at = closeWaiters.indexOf(waiter);
            if (at >= 0) closeWaiters.splice(at, 1);
            rej(new Error("WebSocket close timeout"));
          }, timeout);
          closeWaiters.push(waiter);
        });
      },
      close() {
        socket.destroy();
      },
    };
    const finish = () => {
      if (!settled) {
        settled = true;
        resolve(api);
      }
    };
    socket.on("connect", () => {
      const key = nodeCrypto.randomBytes(16).toString("base64");
      socket.write(
        [
          `GET ${path} HTTP/1.1`,
          `Host: 127.0.0.1:${port}`,
          "Upgrade: websocket",
          "Connection: Upgrade",
          `Sec-WebSocket-Key: ${key}`,
          "Sec-WebSocket-Version: 13",
          ...(token ? [`Authorization: Bearer ${token}`] : []),
          "",
          "",
        ].join("\r\n"),
      );
    });
    socket.on("data", (chunk) => {
      buffer = Buffer.concat([buffer, chunk]);
      if (!upgraded) {
        const index = buffer.indexOf("\r\n\r\n");
        if (index < 0) return;
        const head = buffer.subarray(0, index).toString("latin1");
        api.status = Number(head.split(" ")[1]);
        buffer = buffer.subarray(index + 4);
        if (api.status !== 101) {
          socket.destroy();
          finish();
          return;
        }
        upgraded = true;
        finish();
      }
      while (buffer.length >= 2) {
        const opcode = buffer[0] & 0x0f;
        let length = buffer[1] & 0x7f;
        let offset = 2;
        if (length === 126) {
          if (buffer.length < 4) return;
          length = buffer.readUInt16BE(2);
          offset = 4;
        } else if (length === 127) {
          if (buffer.length < 10) return;
          length = Number(buffer.readBigUInt64BE(2));
          offset = 10;
        }
        if (buffer.length < offset + length) return;
        const payload = buffer.subarray(offset, offset + length);
        buffer = buffer.subarray(offset + length);
        if (opcode === 1) {
          const frame = JSON.parse(payload.toString("utf8"));
          const index = frameWaiters.findIndex((w) => w.predicate(frame));
          if (index >= 0) {
            const waiter = frameWaiters.splice(index, 1)[0];
            clearTimeout(waiter.timer);
            waiter.res(frame);
          } else {
            frames.push(frame);
          }
        } else if (opcode === 8) {
          socket.end();
        }
      }
    });
    socket.on("close", () => {
      closed = true;
      for (const waiter of frameWaiters.splice(0)) {
        clearTimeout(waiter.timer);
        waiter.rej(new Error("WebSocket closed"));
      }
      for (const waiter of closeWaiters.splice(0)) {
        clearTimeout(waiter.timer);
        waiter.res();
      }
    });
    socket.on("error", (error) => {
      if (!settled) {
        settled = true;
        reject(error);
      }
    });
  });
}

test("Registre, activation, isolation, flux et restrictions sans accès externe", async ({
  page,
  request,
}) => {
  test.setTimeout(80000);
  const { csrf } = await (await request.get(base + "settings")).json();
  const headers = (id = crypto.randomUUID()) => ({
    origin,
    "x-csrf-token": csrf,
    "idempotency-key": id,
  });
  const read = async (path) => {
    const r = await request.get(base + path);
    expect(path.startsWith("jobs/") ? [200, 202] : [200]).toContain(r.status());
    return r.json();
  };
  const post = (path, data, id) =>
    request.post(base + path, { headers: headers(id), data });
  const settings = async () => {
    await page.goto("/settings");
    await expect(page.getByText(/CI Alpha · vtest/)).toBeVisible();
  };
  const card = (name) => page.locator("article").filter({ hasText: name });
  const activate = async (name) => {
    const panel = card(name);
    await panel.getByRole("button", { name: "Activer", exact: true }).click();
    await panel.getByText("Synchroniser le catalogue").click();
    await expect(panel.getByText("Consulter les instruments")).toBeVisible();
  };
  await settings();
  expect((await read("exchanges")).map((v) => v.descriptor.venue_id)).toEqual([
    "binance",
    "test-a",
    "test-b",
    "test-c",
    "test-offline",
  ]);
  await activate("CI Alpha");
  await expect(card("CI Alpha").getByText(/Horloge distante/)).toBeVisible();
  const unknownVenue = await request.get(base + "exchanges/unknown");
  expect(unknownVenue.status()).toBe(404);
  expect((await unknownVenue.json()).code).toBe("UNKNOWN_VENUE");
  const unsupportedRead = await request.get(
    base +
      "market/candles?" +
      new URLSearchParams({
        venue: "test-a",
        symbol: "BTCEUR",
        timeframe: "1m",
        from_ms: 0,
        to_ms: 60000,
      }),
  );
  expect(unsupportedRead.status()).toBe(400);
  expect((await unsupportedRead.json()).code).toBe("UNSUPPORTED_INTERVAL");
  const pref = "exchanges/test-a/preferences";
  const edit = (stream_interval, id) =>
    request.patch(base + pref, {
      headers: headers(id),
      data: { stream_interval },
    });
  expect((await edit("1m")).status()).toBe(400);
  const id = crypto.randomUUID();
  expect((await edit("3m", id)).status()).toBe(200);
  expect((await edit("5m", id)).status()).toBe(409);
  const saved = page.waitForResponse(
    (r) => r.url().endsWith(pref) && r.request().method() === "PATCH",
  );
  await card("CI Alpha")
    .getByLabel("Intervalle du graphique direct")
    .selectOption("5m");
  expect((await saved).status()).toBe(200);
  await settings();
  await expect(
    card("CI Alpha").getByLabel("Intervalle du graphique direct"),
  ).toHaveValue("5m");
  await activate("CI Beta");
  await activate("CI Catalogue");
  await expect(
    card("CI Catalogue").getByText(/Historique indisponible/),
  ).toBeVisible();
  await card("CI Indisponible")
    .getByRole("button", { name: "Activer", exact: true })
    .click();
  await card("CI Indisponible").getByText("Synchroniser le catalogue").click();
  await expect(card("CI Indisponible").getByRole("alert")).toContainText(
    "PROVIDER_UNAVAILABLE",
  );
  expect((await read("exchanges/test-a/health")).diagnostic).toBe("SYNCED");
  expect((await read("exchanges/binance")).state).toBe("DISABLED");
  await card("CI Catalogue").getByText("Consulter les instruments").click();
  await expect(page.getByLabel("Plateforme")).toHaveValue("test-c");
  await page.locator("summary").first().click();
  await expect(page.getByText("Historique OHLCV")).toHaveCount(0);
  const w = {
    venue: "test-a",
    symbol: "BTCEUR",
    timeframe: "5m",
    from_ms: 0,
    to_ms: 24 * 300000,
  };
  const watch = {
    venue: w.venue,
    symbol: w.symbol,
    timeframe: "1m",
    enabled: true,
  };
  expect((await post("data/watches", watch)).status()).toBe(400);
  expect((await post("data/imports", { ...w, venue: "test-c" })).status()).toBe(
    400,
  );
  expect((await post("data/imports", { ...w, timeframe: "1m" })).status()).toBe(
    400,
  );
  expect(
    (
      await post("exchanges/test-a/commands", {
        action: "ENABLE",
        api_key: "forbidden",
      })
    ).status(),
  ).toBe(422);
  let staleReplies = 0;
  await page.route(/\/api\/v1\/instruments\?/, async (route) => {
    if (route.request().url().includes("venue=test-a") && staleReplies === 0) {
      staleReplies = 1;
      await route.fulfill({
        status: 409,
        contentType: "application/json",
        body: JSON.stringify({
          code: "STALE_REVISION",
          message: "stale revision",
          details: {},
          request_id: "test",
          retryable: false,
        }),
      });
      return;
    }
    await route.continue();
  });
  await page.goto("/data?venue=test-a");
  await expect.poll(() => staleReplies).toBe(1);
  await expect(page.locator("summary").first()).toContainText("BTCEUR");
  await page.locator("summary").first().click();
  await page.getByText("Suivre en direct").first().click();
  await expect(page.getByRole("status")).toContainText("READY");
  await expect(
    page.getByRole("heading", { name: /test-a · BTCEUR · Spot public · 5m/ }),
  ).toBeVisible();
  await expect(page.locator("canvas").first()).toBeVisible();
  await page.getByText("Arrêter le suivi").click();
  await page.getByText("Historique OHLCV").first().click();
  await expect(
    page.getByRole("combobox", { name: "Période", exact: true }),
  ).toHaveValue("3m");
  const ingest = async (range, expected = "DONE") => {
    const r = await post("data/imports", range);
    expect([200, 202]).toContain(r.status());
    const job = await r.json();
    await expect
      .poll(async () => (await read("jobs/" + job.id)).status)
      .toBe(expected);
  };
  await ingest(w);
  await ingest(w);
  const query = new URLSearchParams(w);
  const bars = await read("market/candles?" + query);
  expect(bars.items).toHaveLength(24);
  expect(bars.freshness).toBe("STALE");
  expect(bars.items[0].close).toBe("123.45");
  const catalog = await read("data/catalog?venue=test-a&symbol=BTCEUR");
  expect(catalog.items[0]).toMatchObject({
    revision: 24,
    missing: 0,
    rows_count: 24,
  });
  expect(catalog.items[0].payload_bytes).toBeGreaterThan(0);
  const other = new URLSearchParams({ ...w, venue: "test-b" });
  expect((await read("market/candles?" + other)).items).toHaveLength(0);
  await ingest({ ...w, symbol: "LTCEUR" }, "ERROR");
  expect((await post("data/imports", w)).status()).toBe(429);
  await ingest({ ...w, venue: "test-b" });
  expect((await read("market/candles?" + other)).items).toHaveLength(24);

  const client = await (await post("agents/indicators")).json();
  const get = (path) =>
    request.get(agent + path, {
      headers: { authorization: "Bearer " + client.token },
    });
  const spec = await (await get("openapi.json")).json();
  const profileClient = await (await post("agents/indicators")).json();
  const profileGet = (path) =>
    request.get(agent + path, {
      headers: { authorization: "Bearer " + profileClient.token },
    });
  const patch = (path, data) =>
    request.patch(base + path, { headers: headers(), data });
  expect(
    (
      await patch("indicators/profiles/short", {
        revision: 0,
        sma_period: 2,
        volume_period: 3,
        bollinger_period: 4,
        bollinger_deviations: 1,
      })
    ).status(),
  ).toBe(200);
  const unknownProfile = await profileGet("indicators/catalog?profile=missing");
  expect(unknownProfile.status()).toBe(404);
  expect((await unknownProfile.json()).code).toBe("UNKNOWN_PROFILE");
  const shortCatalog = await (
    await profileGet("indicators/catalog?profile=short")
  ).json();
  expect(shortCatalog.profile_id).toBe("short");
  expect(shortCatalog.warmup).toBe(4);
  const shortSeries = await (
    await profileGet("indicators?" + query + "&profile=short")
  ).json();
  expect(shortSeries.profile_id).toBe("short");
  expect(shortSeries.items[1].sma).toBeCloseTo(123.45, 2);
  expect(shortSeries.items[2].volume_sma).toBe(1);
  expect(shortSeries.items[2].middle).toBeNull();
  expect(shortSeries.items[3].middle).toBeCloseTo(123.45, 2);
  const standardSeries = await (await profileGet("indicators?" + query)).json();
  expect(standardSeries.profile.sma_period).toBe(20);
  expect(standardSeries.items[1].sma).toBeNull();
  expect((await post("agents/" + profileClient.id + "/revoke")).status()).toBe(
    200,
  );
  const venueDetail = await get("exchanges/test-a");
  expect(venueDetail.status()).toBe(200);
  const venueBody = await venueDetail.json();
  expect(venueBody.descriptor.venue_id).toBe("test-a");
  expect(venueBody.state).toBe("ENABLED");
  expect(venueBody.stream_interval).toBeUndefined();
  expect(venueBody.last).toBeUndefined();
  const venueHealth = await (await get("exchanges/test-a/health")).json();
  expect(venueHealth.venue_id).toBe("test-a");
  expect(Array.isArray(venueHealth.streams)).toBe(true);
  const ajv = new Ajv();
  for (const [template, payload] of [
    ["/api/v1/exchanges/{venue}", venueBody],
    ["/api/v1/exchanges/{venue}/health", venueHealth],
  ]) {
    const schema =
      spec.paths[template].get.responses["200"].content["application/json"]
        .schema;
    expect(ajv.validate(schema, payload)).toBe(true);
  }
  const disabledVenue = await get("exchanges/binance");
  expect(disabledVenue.status()).toBe(403);
  expect((await disabledVenue.json()).code).toBe("VENUE_DISABLED");
  const systemClient = await (await post("agents")).json();
  const systemGet = (path) =>
    request.get(agent + path, {
      headers: { authorization: "Bearer " + systemClient.token },
    });
  expect((await systemGet("exchanges/test-a")).status()).toBe(403);
  expect((await systemGet("exchanges/test-a/health")).status()).toBe(403);
  expect((await post("agents/" + systemClient.id + "/revoke")).status()).toBe(
    200,
  );
  const invalidPage = await get("instruments?venue=test-b&limit=0");
  expect(invalidPage.status()).toBe(400);
  const invalidBody = await invalidPage.json();
  expect(invalidBody.code).toBe("INVALID_PAGE");
  expect(invalidBody.request_id).toBe(invalidPage.headers()["x-request-id"]);
  const unsupported = await get(
    "market/candles?" +
      new URLSearchParams({
        venue: "test-b",
        symbol: "BTCEUR",
        timeframe: "1m",
        from_ms: 0,
        to_ms: 300000,
      }),
  );
  expect(unsupported.status()).toBe(400);
  expect((await unsupported.json()).code).toBe("UNSUPPORTED_INTERVAL");
  const list = await (await get("instruments?venue=test-b&limit=1")).json();
  expect(list.items.map((i) => i.symbol)).toEqual(["BTCEUR"]);
  const second = await (
    await get(
      "instruments?venue=test-b&limit=1&after=" +
        list.next +
        "&revision=" +
        list.snapshot.synced_ms,
    )
  ).json();
  expect(second.items.map((i) => i.symbol)).toEqual(["ETHEUR"]);
  expect((await get("instruments?venue=test-b&mode=LIVE")).status()).toBe(400);
  expect((await get("instruments?venue=binance")).status()).toBe(403);
  const routes = [
    "market/candles?" + other,
    "data/coverage?" + other,
    "indicators?" + other,
    "indicators/status?venue=test-b&symbol=BTCEUR&timeframe=5m",
  ];
  for (const route of routes) {
    const response = await get(route);
    expect(response.status()).toBe(200);
    const payload = await response.json();
    const schema =
      spec.paths[base + route.split("?")[0]].get.responses["200"].content[
        "application/json"
      ].schema;
    expect(new Ajv().validate(schema, payload)).toBe(true);
    expect(payload.age_ms).toBeGreaterThan(0);
    expect((await request.get(agent + route)).status()).toBe(401);
  }
  expect(
    (await get("market/candles?" + other + "&environment=Demo")).status(),
  ).toBe(400);
  await settings();
  page.on("dialog", (d) => d.accept());
  await card("CI Beta").getByText("Désactiver", { exact: true }).click();
  await expect(
    card("CI Beta").getByText("Activer", { exact: true }),
  ).toBeVisible();
  for (const route of routes) expect((await get(route)).status()).toBe(403);
  const disabledClient = await (await post("agents/indicators")).json();
  const disabledGet = (path) =>
    request.get(agent + path, {
      headers: { authorization: "Bearer " + disabledClient.token },
    });
  expect((await disabledGet("exchanges/test-b")).status()).toBe(403);
  expect((await disabledGet("exchanges/test-b/health")).status()).toBe(403);
  await post("agents/" + disabledClient.id + "/revoke");
  expect((await read("market/candles?" + other)).items).toEqual(bars.items);
  await post("agents/" + client.id + "/revoke");
  expect((await get(routes[0])).status()).toBe(401);
  await card("CI Beta").getByText("Activer", { exact: true }).click();
  await expect(
    card("CI Beta").getByText("Désactiver", { exact: true }),
  ).toBeVisible();
  const watchRequest = {
    venue: "test-b",
    symbol: "BTCEUR",
    timeframe: "5m",
    enabled: true,
  };
  expect((await post("data/watches", watchRequest)).status()).toBe(200);
  await expect
    .poll(async () => (await read("data/watches")).items[0]?.feed.status, {
      timeout: 10000,
    })
    .toBe("READY");
  expect(
    (await post("data/watches", { ...watchRequest, enabled: false })).status(),
  ).toBe(200);
  await expect
    .poll(async () => (await read("data/watches")).items.length)
    .toBe(0);
  const wsSystem = await (await post("agents")).json();
  const deniedWs = await openAgentSocket(18441, "/api/v1/ws", wsSystem.token);
  expect(deniedWs.status).toBe(403);
  await post("agents/" + wsSystem.id + "/revoke");
  const streamingClient = await (await post("agents/market")).json();
  const ws = await openAgentSocket(18441, "/api/v1/ws", streamingClient.token);
  expect(ws.status).toBe(101);
  ws.send({
    stream: "market",
    venue: "test-b",
    symbol: "BTCEUR",
    timeframe: "5m",
  });
  const event = await ws.next((frame) => frame.type === "market", 10000);
  expect(event.schema_version).toBe(1);
  expect(event.stream_id).toBe("test-b:public:spot:BTCEUR:5m");
  expect(event.payload.status).toBe("READY");
  expect(typeof event.seq).toBe("number");
  expect(
    (await post("agents/" + streamingClient.id + "/revoke")).status(),
  ).toBe(200);
  await ws.closed(10000);
  expect((await openAgentSocket(18441, "/api/v1/ws", "invalid")).status).toBe(
    401,
  );
  expect((await openAgentSocket(18441, "/api/v1/ws")).status).toBe(401);
  expect((await read("health")).live).toBe(false);
});
