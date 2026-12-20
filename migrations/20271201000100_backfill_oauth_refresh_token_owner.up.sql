-- no-transaction
-- Backfills the client and the user of the refresh tokens that predate them from their access token, when that one is
-- still there. The tokens are updated 1000 at a time, each batch in a transaction of its own (COMMIT inside a DO block,
-- which needs the file to run outside a transaction), so a table of any size holds no long lock and no long snapshot.
-- A batch takes only the rows that still lack the client and whose access token has one, so the loop ends when none
-- is left; SKIP LOCKED leaves a row that a running request holds to the next pass, and the file is safe to run again.
-- One statement per file, as the index migrations: sqlx sends a no-transaction file as one simple query. The DO block is
-- one statement for DATABASE_STATEMENT_TIMEOUT, so on a large table raise it for the migrate step (docs/operations.md).
DO $$
DECLARE
    updated integer;
BEGIN
    LOOP
        UPDATE oauth2_refresh_tokens AS refresh
        SET client = access.client, user_identifier = access.user_identifier
        FROM oauth2_access_tokens AS access
        WHERE access.identifier = refresh.access_token
          AND refresh.identifier IN (
              SELECT candidate.identifier
              FROM oauth2_refresh_tokens AS candidate
              WHERE candidate.client IS NULL AND candidate.access_token IS NOT NULL
              ORDER BY candidate.identifier
              LIMIT 1000
              FOR UPDATE OF candidate SKIP LOCKED
          );
        GET DIAGNOSTICS updated = ROW_COUNT;
        EXIT WHEN updated = 0;
        COMMIT;
    END LOOP;
END
$$;
