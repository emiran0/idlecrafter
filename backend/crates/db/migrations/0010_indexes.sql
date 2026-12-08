-- Index tuning from the Phase 11 load test (BACKEND §8). Measured with `EXPLAIN (ANALYZE,
-- BUFFERS)` on a 10k-player dataset (`api-load seed-dataset`); every other hot query already
-- ran on index scans under 1 ms.
--
-- `GET /market/history` aggregated qty and price from the heap: 1 886 buffers for 90 days of
-- one item. Carrying both columns in the index makes it an index-only scan (75 buffers).
DROP INDEX market_trades_item_idx;
CREATE INDEX market_trades_item_idx ON market_trades (item_key, created_at) INCLUDE (qty, unit_price);
