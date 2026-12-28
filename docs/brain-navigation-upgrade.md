# Grevidea upgrade guide

The upgrade branch is based on a8ab81ef738ff50256ce71c2f1ef5019b249956a. It includes the app and backend changes, migration 008 and CI configuration.

## What changed

- Sign-in and registration now require a successful gateway response. The previous local preview opened cached profiles for arbitrary passwords. A local-only profile has no server login until the user creates an account. Google sign-in exchanges an SDK identity token with the gateway. The app keeps the session token in memory.
- The Flutter drawer contains the feature groups and direct routes. The numbered shortcut is gone. The menu background now covers the underlying page. Tracker labels and the sign-in header can wrap when space is tight.
- The gateway checks account status on authenticated requests and live updates. GCI uses a dedicated service client and a separate operator boundary. Consumer chat history is scoped to the user and feature. Developer commands are excluded from chat.
- The app sends catalog requests to the gateway, which asks GCI for a result or permission to delegate that same feature. The gateway retains authorization, external data access and ledger writes. Emergency dispatch bypasses AI. The catalog includes activity summaries, household savings, trip comparison, eco garden, mission receipts, report and project views, AQI forecasting and household guidance.
- The two task screens now use the same three GCI-selected daily missions. GCI prioritizes categories with fewer entries in the last 30 days. Each mission covers one log category for one calendar day in Asia/Kolkata. A matching synced entry from the same user supplies the evidence. The receipt proves an entry was logged. It cannot independently establish that a physical action occurred or that an emissions estimate is accurate.
- The migration reconciles earlier entries and new activity inserts, then records the award in the same transaction as completion. Rechecking an already completed mission returns its receipt with zero extra credit. Legacy habit reports retain receipts but no longer earn points by themselves. The app refreshes the balance from the server.
- AQI lookup uses a supplied city or both coordinates and reports model data with its source. Unavailable data does not establish a safe air quality level.

## Rollout order

1. Back up the database. In staging, apply the existing migrations through 007, then run backend/axum_gateway/migrations/008_mission_evidence.sql. Use both 002 files on a fresh database. Confirm the users, activity_events, daily_challenges, habit_claims and green_points_ledger tables exist. The gateway does not apply this migration automatically.
2. Supply BRAIN_SERVICE_TOKEN to both the Python process and Rust gateway. Use a separate JWT_SECRET in Rust. Each must have at least 32 bytes. Set a separate BRAIN_ADMIN_TOKEN in Python only if operator endpoints are needed. Use the process environment or a secrets manager. Keep these values out of Flutter.
3. Start the FastAPI app from backend with uvicorn app.main:app --host 127.0.0.1 --port 8000. Configure an AI provider for language features. Use DATABASE_URL and BRAIN_URL for the gateway. Remote GCI connections require HTTPS. The local default is http://127.0.0.1:8000. Set WEB_ORIGIN to the exact Flutter web origin for browser clients.
4. Start the Rust gateway from backend/axum_gateway with cargo run --locked. Check /health for database_connected, brain_connected and ai_configured separately. Model configuration alone does not prove provider availability.
5. Build Flutter with API_BASE_URL set via --dart-define to the gateway URL accessible from the device. Use HTTPS for a remote gateway. The default is the hosted gateway at `https://grevidea-api.onrender.com`. For Google sign-in, configure matching GOOGLE_WEB_CLIENT_ID in Flutter and GOOGLE_CLIENT_ID in Rust.

## Android test builds

The Android workflow builds a test-signed APK with Flutter 3.47.2. The build checks the hosted gateway before packaging. Set the repository variable `API_BASE_URL` to override the gateway origin. Supabase is the gateway's storage provider. The app cannot use a Supabase URL in place of the gateway. For Google sign-in, set the public `GOOGLE_WEB_CLIENT_ID` and register the Android package and signing certificate with the identity provider.

For USB testing only, build with `--dart-define=API_BASE_URL=http://127.0.0.1:3000`. Start GCI and the gateway, connect an authorized device over USB and run `adb reverse tcp:3000 tcp:3000`. Check `http://127.0.0.1:3000/health` on the phone before attempting sign-in. The port mapping may need to be restored after reconnecting. Test builds can have different signing keys, so use a clean test device or profile. Preserve local data before removing an existing installation.

## Verification

- Run the Python suite from backend with `python -m pytest tests`. It includes the real GCI lifespan and authenticated readiness check.
- The gateway workflow runs the Rust tests and starts a disposable PostGIS database, GCI, gateway and fixtures. Always run the acceptance scripts against disposable services. They create accounts, records and delivery jobs.
- Run Flutter tests from frontend with `flutter test`. The separate Android workflow verifies the APK signature and publishes an artifact with a SHA-256 checksum.
- Run `python -m scripts.probe_ai` from backend with settings injected through the process environment. The check uses no application data and ignores dotenv files. It asks each configured model one RGB question with fallback disabled. The GitHub workflow uses a temporary Ollama server with llama3.2:1b when no Ollama endpoint is configured. Check each result separately. A skipped provider has not been validated.
- For a gateway-only database, review `backend/axum_gateway/ops/restrict_mission_access.sql` separately after migration 008. The optional script enables row-level security and removes direct Data API permissions on five tables and two functions. Check the gateway role and any existing direct clients before applying it. Review the other application tables independently.
