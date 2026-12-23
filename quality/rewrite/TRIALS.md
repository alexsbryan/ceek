# Reproducible private trials

`quality/rewrite/trials.py` is a standard-library runner for one bounded trial
of a candidate against an explicit store. It has three operations:

- **preflight** validates the candidate, case, asset manifest, grant, resource
  ceilings and scenario module without writing anything.
- **run** validates the same inputs, claims a new private output directory
  outside Git, runs the scenario once and writes a redacted summary next to
  the raw artifacts.
- **verify** rechecks a saved run against the same files and ceilings.

The runner never contacts a network, never chooses a fallback candidate, never
defaults a missing input or grant and never prints raw data in a refusal. A
real trial still needs an operator grant, as described in
[PATH.md](PATH.md). Scenario owners use this module to make synthetic and
checked-in cases reproducible and to keep private evidence out of committed
results. Expected answers, keys and graders stay in evaluation, outside
product inputs.

## Files

Each trial names four files explicitly. `.json` and `.toml` are both accepted.
Relative paths resolve from the file that contains them.

### Candidate

```json
{
  "name": "ceek-rewrite",
  "revision": "0123456789abcdef0123456789abcdef01234567",
  "binary": "path/to/ceek",
  "binary_sha256": "<64 lowercase hexadecimal digits>"
}
```

`name` is nonempty text, `revision` is 40 lowercase hexadecimal digits, and
`binary` must exist, match `binary_sha256` and be executable.

### Case

```json
{
  "case": "quic",
  "scope": "One sentence naming what this trial covers.",
  "expected": ["Observable behavior that must hold."],
  "rejected": ["Negative control that must be refused."],
  "scenario": "scenario.py"
}
```

`expected` and `rejected` are nonempty strings or nonempty lists of strings;
they are copied into the summary so a result always states its scope and both
sides of the check. `scenario` resolves to a Python file that defines
`run(ctx)`.

### Assets

```json
{
  "case": "quic",
  "assets": [
    {
      "name": "minutes",
      "path": "store/minutes.txt",
      "sha256": "<64 lowercase hexadecimal digits>"
    }
  ]
}
```

Every asset is required. Asset names are unique and safe identifiers. The
manifest `case` must match the case file. A missing file is refused by name
(for example `missing asset: history_query`), never skipped. Every digest is
checked before the scenario runs.

### Grant

```json
{
  "grant": "operator-grant-id",
  "case": "quic",
  "revision": "0123456789abcdef0123456789abcdef01234567",
  "binary_sha256": "<64 lowercase hexadecimal digits>",
  "case_sha256": "<64 lowercase hexadecimal digits>",
  "assets_sha256": "<64 lowercase hexadecimal digits>",
  "scenario_sha256": "<64 lowercase hexadecimal digits>",
  "ceilings": {
    "wall_s": 120,
    "searches": 12,
    "fetches": 40,
    "rounds": 3,
    "tokens": 4000,
    "spend": 0.0
  },
  "private_sentinels": ["known-private-marker"]
}
```

The grant binds the exact case file bytes, scenario file bytes, asset
manifest bytes, candidate revision and candidate binary digest. The case file
names the scenario only by path, so `scenario_sha256` is required. The digest
fields are SHA-256 over the exact file bytes. A changed pin, case, scenario,
asset manifest, binary or file digest fails closed before any output directory
is created.

The only ceiling keys are `searches`, `fetches`, `rounds`, `tokens`, `wall_s`
and `spend`. Counts are nonnegative integers, `spend` and `wall_s` are finite
nonnegative numbers, and `wall_s` must be positive and present. The grant is
the authorized maximum. The caller passes the trial ceilings explicitly; they
must contain the same keys as the grant and may not exceed any grant value.

`private_sentinels` is optional. Each listed marker is checked against the
redacted summary and commands. The summary must never contain one. Raw files
may contain them and stay only under `raw/`.

## Scenario interface

A scenario is a Python file with one required function:

```python
def run(ctx):
    result = ctx.command([str(ctx.candidate.binary), str(ctx.assets["minutes"])])
    ctx.write_raw("transcript.txt", result.stdout)
    ctx.charge("searches", 1)
    return {"summary_count": len(result.stdout.split())}
```

`run` returns a mapping of redacted, finite JSON values. It must not copy raw
asset content, keys or private text into that mapping. The runner validates the
mapping and refuses non-finite numbers, non-string keys and unsupported types.

`ctx` exposes:

- `ctx.candidate`: `name`, `revision`, `binary` (resolved `Path`),
  `binary_sha256`.
- `ctx.case`: `name`, `scope`, `expected`, `rejected`, `scenario`,
  `scenario_sha256`, `sha256`.
- `ctx.assets`: mapping of asset name to validated resolved `Path`.
- `ctx.asset_hashes`: mapping of asset name to expected SHA-256.
- `ctx.grant`: the parsed grant fields, including `grant`, `case`, `revision`,
  `ceilings` and `private_sentinels`.
- `ctx.ceilings`: the explicit ceilings for this run.
- `ctx.output_dir` and `ctx.raw_dir`: private paths under the output root.
- `ctx.command(argv, *, cwd=None, env=None, timeout=None, check=True)`:
  runs `argv` without a shell. It captures stdout and stderr as bytes into
  private raw files, records a normalized command entry in the summary and
  returns `CommandResult(argv, returncode, duration_s, stdout, stderr)`. The
  timeout is capped by the remaining `wall_s`. `check=True` refuses a nonzero
  exit code; `check=False` lets the scenario inspect an expected rejection.
- `ctx.write_raw(name, data)`: stores bytes or text under `raw/<name>` and
  records its digest and size in the summary. Names are relative and must not
  traverse directories.
- `ctx.charge(key, amount=1)`: debits a resource ceiling. It refuses an
  unknown key, a negative or non-finite amount, a non-integer count, charging
  `wall_s` directly or any amount that exceeds the ceiling.

Raw stdout, stderr and artifacts never enter the summary. Command arguments
replace the resolved candidate binary, asset paths, output directory and raw
directory with `{candidate}`, `{asset:<name>}`, `{output}` and `{raw}`, so
committed summaries need not contain machine paths. A scenario may raise
`trials.TrialError` for a scenario-specific refusal; other exceptions are
reported by type only. Refusal messages are scrubbed if they contain a declared
private sentinel.

## Python API

```python
from trials import preflight, run, verify

preflight(candidate, case, assets, grant, ceilings=ceilings, output_dir=out)
summary = run(candidate, case, assets, grant, out, ceilings=ceilings)
verified = verify(out, candidate, case, assets, grant, ceilings=ceilings)
```

All four file arguments are paths. `run` requires a new `output_dir` whose
parent exists and which resolves outside the repository. `preflight` checks
the same target when `output_dir` is supplied. `verify` returns the verified
summary mapping. Every refusal raises `TrialError` with a short message naming
only fields, logical asset names, digests or codes.

## Command line

```sh
python3 quality/rewrite/trials.py preflight \
  --candidate candidate.json --case case.json \
  --assets assets.json --grant grant.json \
  --ceiling wall_s=120 --ceiling searches=12 --ceiling fetches=40 \
  --ceiling rounds=3 --ceiling tokens=4000 --ceiling spend=0 \
  --output /private/tmp/trial-output

python3 quality/rewrite/trials.py run \
  --candidate candidate.json --case case.json \
  --assets assets.json --grant grant.json \
  --ceiling wall_s=120 --ceiling searches=12 --ceiling fetches=40 \
  --ceiling rounds=3 --ceiling tokens=4000 --ceiling spend=0 \
  --output /private/tmp/trial-output

python3 quality/rewrite/trials.py verify \
  --candidate candidate.json --case case.json \
  --assets assets.json --grant grant.json \
  --ceiling wall_s=120 --ceiling searches=12 --ceiling fetches=40 \
  --ceiling rounds=3 --ceiling tokens=4000 --ceiling spend=0 \
  --output /private/tmp/trial-output
```

Successful commands print one JSON object to stdout. Refusals print
`trials: <reason>` to stderr and exit 2.

## Output layout and verification

`run` creates the output root with mode `0700`; the root must be outside the
Git repository and must not already exist. A second launch against the same
directory is refused as a duplicate launch, even if the first run finished.

```text
<output>/
  claim.json       binding written before the scenario starts
  summary.json     redacted record, written last when the run completes
  raw/             mode 0700; command output and scenario artifacts, mode 0600
    commands/001.stdout
    commands/001.stderr
    ...
```

`summary.json` records the format and status, case scope with expected and
rejected behavior, candidate and grant bindings, asset hashes and sizes,
ceilings, measured usage, normalized commands, raw artifact hashes and sizes,
the scenario digest and redacted results. The `claim.json` binding is written
before the scenario starts; `summary.json` is written only after the scenario
returns and passes every check.

`verify` refuses an absent output directory, a non-private directory, a
missing claim or summary, a status other than `complete`, changed fields or
bindings, a ceiling or usage violation, a missing or altered raw artifact, an
unlisted raw file, a malformed command entry, invalid results or a declared
private sentinel in the summary. An interrupted run leaves `claim.json` and
possibly raw files with no `summary.json`, so it cannot verify as complete.
The SHA-256 of `summary.json` is the externally recorded digest for a receipt.

## Refusal summary

- Missing candidate, case, assets, grant or scenario file; malformed JSON/TOML,
  duplicate keys, non-finite JSON constants or a non-object root.
- Wrong revision, case name, case digest, scenario digest, asset manifest
  digest, binary digest or asset digest.
- An asset that is absent, including a missing historical checkout; the
  refusal names the logical asset.
- A ceiling missing `wall_s`, using an unknown key, exceeding the grant or
  missing an authorized key.
- An output directory inside the repository, a symlink, an existing directory
  (duplicate launch), a missing parent or non-private permissions.
- A scenario charge over a ceiling, a command timeout or wall overrun, a
  nonzero command with `check=True`, a non-finite or non-JSON result, or a
  private sentinel in the summary.
- Any incomplete or tampered raw artifact during verification.

## Row tests

From the repository root:

```sh
python3 -m unittest discover -s quality/rewrite -p test_trials.py
```

The tests build only synthetic temporary stores and a fake candidate binary.
They cover a full preflight/run/verify round trip and CLI, wrong pins and
digest mismatches, duplicate launch, absent grant and unauthorized scope, a
private sentinel kept out of the summary (including a refused leak and a
tampered summary), an incomplete run, a missing historical input named by the
refusal, ceiling/timeout/raw-tamper refusals, and a private output directory
outside the repository.
