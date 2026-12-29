# Install counter

Run these in this folder.

1. `npx wrangler login`
2. `npx wrangler d1 create oxify-ping`, then put the ID it prints in `wrangler.toml`.
3. `npx wrangler d1 execute oxify-ping --remote --command "CREATE TABLE counts (key TEXT PRIMARY KEY, n INTEGER NOT NULL)"`
4. `npx wrangler deploy`
5. `npx wrangler secret put DASH_PASSWORD`, then type a long password for the dashboard.
6. On GitHub: Settings, Secrets and variables, Actions, Variables. Add `OXIFY_PING_URL` with the address that the deploy printed.

See the numbers: open the address in a browser and enter the password (any user name).

Or in a terminal:

`npx wrangler d1 execute oxify-ping --remote --command "SELECT * FROM counts ORDER BY key"`

`day:` is daily active installs, `month:` monthly, `installs` all installs ever. They are estimates: anyone can send fake pings.
