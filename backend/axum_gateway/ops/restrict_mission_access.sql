-- Run as the application table owner after 008. The Rust gateway must use
-- the table owner or a trusted BYPASSRLS connection, never the Data API roles.
BEGIN;
SET LOCAL lock_timeout = '5s';
DO $guard$
DECLARE
    app_table text;
    api_role text;
BEGIN
    FOREACH app_table IN ARRAY ARRAY[
        'users', 'activity_events', 'daily_challenges', 'green_points_ledger', 'habit_claims'
    ] LOOP
        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY', app_table);
        EXECUTE format('REVOKE ALL PRIVILEGES ON TABLE public.%I FROM PUBLIC', app_table);
        FOREACH api_role IN ARRAY ARRAY['anon', 'authenticated'] LOOP
            IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = api_role) THEN
                EXECUTE format('REVOKE ALL PRIVILEGES ON TABLE public.%I FROM %I', app_table, api_role);
            END IF;
        END LOOP;
    END LOOP;
END
$guard$;
REVOKE EXECUTE ON FUNCTION public.reconcile_mission(uuid,uuid), public.on_activity_mission() FROM PUBLIC;
DO $functions$
DECLARE
    api_role text;
BEGIN
    FOREACH api_role IN ARRAY ARRAY['anon', 'authenticated'] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = api_role) THEN
            EXECUTE format('REVOKE EXECUTE ON FUNCTION public.reconcile_mission(uuid,uuid), public.on_activity_mission() FROM %I', api_role);
        END IF;
    END LOOP;
END
$functions$;
COMMIT;
