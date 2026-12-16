# svrn baseline for the zoracite comparison (step one, bar 4)

Recorded 2026-10-22 16:48Z against the local svrn (`sovereign-stock run`
on 127.0.0.1:9741, cw-rails brought up with `sovereign mesh up`), manifest
OICP 0.4.0, primary model `deepseek-flash`. zoracite at `0d7fbed`, run from
a detached worktree so zoracite's tree was not touched:

    ZORACITE_LIVE_SVRN=http://127.0.0.1:9741 cargo test -p zoracite \
      --test live_conformance the_live_run_records_its_replies_and_prints_its_table -- --nocapture
    curl /oicp/v1/capabilities  -> oicp-manifest.json ({"status", "body"})
    cargo test -p zoracite --test ledger -- --ignored write_the_ledger_from_the_recorded_inputs

- `recording.json`: the 25 replies (search, verify and align answered with
  spans and verdicts; the 0 ms `operation_missing` takes are the adapter's
  own local refusals).
- `oicp-manifest.json`, `EXTENSIBILITY.md`, `live-table.txt`: the manifest,
  the regenerated ledger and the suite's table.

The daemon process started 2026-10-21 09:25 local, after `4b029d3d0`
(2026-10-20 22:06) was commonwealth-ai's HEAD; /status names no build
commit, so the binary's commit is inferred, not read. Verify verdicts come
from the daemon's judge model, so the comparison is per operation (served
or missing) and per reply shape, not verdict for verdict. The MCP tool list
was not re-recorded (`/mcp` refused an unauthenticated initialize with 400);
the port serves no MCP in step one.
