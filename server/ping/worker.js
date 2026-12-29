// Adds one to a few totals. Nothing about the sender is read or kept.
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method !== "POST") return new Response(null, { status: 405 });
    const day = new Date().toISOString().slice(0, 10);
    const keys = [`day:${day}`];
    if (url.searchParams.get("month") === "1") keys.push(`month:${day.slice(0, 7)}`);
    if (url.searchParams.get("new") === "1") keys.push("installs");
    const add = env.DB.prepare(
      "INSERT INTO counts (key, n) VALUES (?, 1) ON CONFLICT(key) DO UPDATE SET n = n + 1",
    );
    await env.DB.batch(keys.map((key) => add.bind(key)));
    return new Response(null, { status: 204 });
  },
};
