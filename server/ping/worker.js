// Adds one to a few totals. Nothing about the sender of a ping is read or kept.
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method === "GET" && url.pathname === "/") return dashboard(request, env);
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

// The browser asks for a name and a password. Any name will do.
function allowed(request, password) {
  const [scheme, value] = (request.headers.get("Authorization") ?? "").split(" ");
  if (!password || scheme !== "Basic" || !value) return false;
  try {
    const text = atob(value);
    return text.slice(text.indexOf(":") + 1) === password;
  } catch {
    return false;
  }
}

async function dashboard(request, env) {
  if (!allowed(request, env.DASH_PASSWORD)) {
    return new Response("Password needed", {
      status: 401,
      headers: { "WWW-Authenticate": 'Basic realm="Oxify installs"' },
    });
  }
  const { results } = await env.DB.prepare("SELECT key, n FROM counts").all();
  const counts = new Map(results.map((row) => [row.key, row.n]));
  const now = Date.now();
  const days = [...Array(30).keys()].map((i) => {
    const day = new Date(now - (29 - i) * 86400000).toISOString().slice(0, 10);
    return { day, n: counts.get(`day:${day}`) ?? 0 };
  });
  const month = days[29].day.slice(0, 7);
  const top = Math.max(1, ...days.map((d) => d.n));
  const card = (label, n) => `<div class="card"><b>${Number(n)}</b><span>${label}</span></div>`;
  const bars = days
    .map((d) => `<i title="${d.day}: ${d.n}" style="height:${(100 * d.n) / top}%"></i>`)
    .join("");
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Oxify installs</title>
<style>
body{margin:0 auto;max-width:720px;padding:24px 16px;background:#111;color:#eee;font:16px system-ui,sans-serif}
.cards{display:flex;flex-wrap:wrap;gap:12px}
.card{flex:1 1 140px;background:#1c1c1c;border-radius:12px;padding:16px}
.card b{display:block;font-size:32px}
span,h2,p{color:#999}
h2{font-size:14px;margin-top:32px}
.chart{display:flex;align-items:flex-end;gap:3px;height:180px;border-bottom:1px solid #333}
.chart i{flex:1;background:#1db954;border-radius:3px 3px 0 0}
p{display:flex;justify-content:space-between;font-size:12px;margin:6px 0}
</style></head><body>
<h1>Oxify installs</h1>
<div class="cards">
${card("Active today", days[29].n)}
${card("Active yesterday", days[28].n)}
${card("Active this month", counts.get(`month:${month}`) ?? 0)}
${card("Installs ever", counts.get("installs") ?? 0)}
</div>
<h2>Daily active installs, last 30 days (highest: ${Math.max(...days.map((d) => d.n))})</h2>
<div class="chart">${bars}</div>
<p><span>${days[0].day}</span><span>${days[29].day} (UTC)</span></p>
</body></html>`;
  return new Response(html, {
    headers: { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" },
  });
}
