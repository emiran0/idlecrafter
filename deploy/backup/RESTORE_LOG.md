# Restore drill log

Monthly, on the staging host: `backup/restore-drill.sh` (INFRA §5). It restores the latest prod
snapshot into a scratch database, checks it and drops it. Copy its output line here.

| Date | Snapshot | Taken | Migration | Users | Players | Audit rows | Result |
|---|---|---|---|---|---|---|---|
| 2026-12-09 | 5939066e | 2026-12-09T08:35:44 | 10 | 0 | 0 | 0 | OK |
