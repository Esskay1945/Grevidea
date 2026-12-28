# Running the Grevidea mobile backend

Build from the repository root with `docker build -t grevidea backend`. The container exposes the Rust gateway on `PORT` (8080 by default). It starts the Python service on loopback and checks authenticated readiness before listening. Stopping either process ends the container. The image contains no GitHub Actions secrets.

## Server configuration

Supply values at runtime using the host's secret store. Use a private database connection with TLS and a role able to access the tables protected by migration 008. Configure a session-capable Postgres endpoint for live notifications. Never pass a database URL or provider credential to Flutter.

| Setting | Purpose |
| --- | --- |
| `DATABASE_URL` | Postgres connection for the gateway |
| `JWT_SECRET` | Stable random signing key, at least 32 bytes, shared by all replicas |
| `GEMINI_API_KEY`, `GROQ_API_KEY` | Primary and fallback language models |
| `TAVILY_API_KEY`, `OPENALEX_API_KEY` | Web and academic search when selected in ClimateGPT |
| `GOOGLE_CLIENT_ID` | Public web OAuth client ID for Google sign-in |
| `WEB_ORIGIN` | Exact origin for a browser client if enabled |

The supervisor generates a fresh internal service credential per container. No administrator endpoint is enabled. Ollama and the background SEAL loop are off by default. GCI stores local state in the container's temporary filesystem. Chat history is process-local. Restarts or replica changes can clear it. Account and ledger data use Postgres. For delivery workers, use an always-running host with background CPU. Configure and test external relays before enabling public delivery features.

## Phone connection

After deploying behind HTTPS, verify that `/health` returns healthy with database and brain connected. The configuration flag for AI does not prove that a provider answers. Verify a signed-in ClimateGPT question with Web and Papers selected. The Android workflow defaults to `https://grevidea-api.onrender.com`. Override it with the repository variable `API_BASE_URL` if the service moves. The release check requires the public gateway to report the database, GCI and AI configuration as ready and to reject unauthenticated chat requests. For Google login, set `GOOGLE_WEB_CLIENT_ID` to the matching public client ID and register the Android release certificate.

For a local test with server environment variables already set in your shell, run the following commands.

```sh
docker run --rm -p 127.0.0.1:3000:8080 -e DATABASE_URL -e JWT_SECRET -e GEMINI_API_KEY -e GROQ_API_KEY -e TAVILY_API_KEY -e OPENALEX_API_KEY grevidea
```

In a second terminal run `adb reverse tcp:3000 tcp:3000` for an authorized USB device with a loopback build. A GitHub Actions test run ends when the job completes and cannot serve requests from a phone.
