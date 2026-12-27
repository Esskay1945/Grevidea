# Grevidea upgrade guide

The patch targets Esskay1945/Grevidea at a8ab81ef738ff50256ce71c2f1ef5019b249956a. It contains source changes, tests, a migration and CI configuration. Existing APKs do not include these changes.

## Applying the patch

From a clean checkout at the base commit, use the path to the extracted patch in these commands.

```sh
git switch -c repair/brain-navigation
git apply --check Grevidea-upgrade.patch
git apply --index Grevidea-upgrade.patch
git diff --cached --check
```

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
5. Build Flutter with API_BASE_URL set via --dart-define to the gateway URL accessible from the device. Use HTTPS for a remote gateway. The default localhost address refers to the device itself. For Google sign-in, configure matching GOOGLE_WEB_CLIENT_ID in Flutter and GOOGLE_CLIENT_ID in Rust.

## Verification and limits

- Python ran 21 tests with isolated state, in-process ASGI requests and simulated provider calls. Catalog checks cover dispatch decisions, not successful execution of every external integration.
- Rust ran 16 unit tests with the locked dependency set. These include provider token validation, planning input conversion and account validation.
- Flutter ran 49 tests twice, once with Flutter test fonts and once with Windows fonts. Testing used the SDK frontend compiler and flutter_tester directly because this session could not write the shared SDK lockfile. Test runs used local assets. The map tile requests were blocked by the test HTTP client.
- The CI workflow starts a disposable PostGIS database, GCI, gateway and provider fixtures. The extended gateway acceptance test checks that missing evidence fails, different accounts stay isolated and retries award only once. Run that workflow before rollout. The local session had no running PostGIS or Docker service, so these live checks and the migration remain unverified.
- No production deployment, physical-device testing, new signed APK, live OAuth exchange, real AI-provider request or emergency delivery was performed.
