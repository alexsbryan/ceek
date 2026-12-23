# Local release smoke check

`releasecheck.py` rehearses an isolated install of one explicitly named ceek
binary from one explicitly named source revision. It uses only the shipped
offline fixtures, temporary empty roots and the Python standard library. It
calls no model or network service and never reads or writes a user
installation, shell profile, package manager prefix or existing corpus root.

## Reproducible locked build

From the repository root, build the independent workspace with its lockfile:

```sh
cd rewrite
cargo build --locked --release -p ceek
cd ..
```

Record the full candidate revision and the executable digest for the platform.
The digest command is `sha256sum` on Fedora and `shasum -a 256` on macOS:

```sh
revision=$(git rev-parse HEAD)
sha256sum rewrite/target/release/ceek
# macOS: shasum -a 256 rewrite/target/release/ceek
```

## Isolated smoke run

From the repository root, pass the explicit binary, full revision and the
expected executable digest:

```sh
digest=$(python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' \
  rewrite/target/release/ceek)
python3 quality/rewrite/releasecheck.py \
  --binary rewrite/target/release/ceek \
  --revision "$revision" \
  --expected-sha256 "$digest" \
  --output /tmp/ceek-release-receipt.json
```

`--binary` must be a regular executable file and `--revision` must be 40
lowercase hexadecimal digits. A missing binary, a non-executable path or a
digest mismatch is refused before any temporary root is created. On success
the driver prints one JSON receipt (or writes it to `--output`) and exits 0;
a refusal prints `refused: <reason>` to stderr and exits 1. The driver also
accepts `--fixtures DIR` to point at a copy of `rewrite/fixtures`; the default
is the checked-in fixtures beside the module.

The smoke performs one offline round trip in a fresh temporary directory:

1. Build Falkirk, ask `tram.cost`, reopen the exact citation and check the row.
2. Pack the pinned revision, verify the package read-only, and install it into
   two independent empty roots (`clean-1` and `clean-2`). Both roots must
   return the same pinned answer and citation IDs.
3. Run local research in the first clean root, replay it with `verify-run`,
   render it with `render-verified`, and verify the same pinned report in the
   second clean root.
4. Build, pack, verify and reinstall Wessex, then reopen the gold rows and the
   scoped `attribution.scholar --value Efe` miss over 20 examined sections.

### Controls

The receipt records exact command exit status and stderr for both damage
controls:

- **Damaged package / corrupt layer:** copy the packed Falkirk package, replace
  `documents.parquet` with invalid bytes, and require both `verify-package` and
  `install` into a fresh root to refuse with `document digest mismatch`.
- **Modified and forged research report:** change the first recorded quote or
  change a claim verdict to `Passed`, and require both `verify-run` and
  `render-verified` to refuse (`round 1 does not match replay` or `run state
  does not match replay`).

A control that is accepted fails the smoke run.

### Receipt

The receipt is deterministic for one binary, revision, fixture set and
platform, and contains no temporary paths:

- `platform`: operating system, release and machine architecture.
- `binary`: basename, byte size and SHA-256 digest.
- `ids`: normalized corpus references, citation hashes, examined document IDs,
  the two clean-install answer summaries, research claim/witness IDs and the
  Wessex read summaries.
- `evidence`: reopened citation check, exact passage metadata, package
  verification, research replay, rendered Markdown digest, and the
  independent-install comparison flags.
- `refusals`: `damaged_package`, `modified_report` and `forged_report` with
  the exact exit status and stderr of each refused command.

The Python API exposes `run_smoke(binary, revision, *, expected_sha256=None,
fixtures=None)` and `verify_receipt(receipt, binary, revision, *,
expected_sha256=None)`. Refusals raise `ReleaseRefusal`. `verify_receipt`
checks that a receipt names the same revision, executable digest, size and
name as the supplied binary.

## Removal and user installations

Every root, package, report and tampered copy lives inside the driver's
temporary directory and is removed when the run ends. The driver never installs
the binary into `PATH`, `~/.local`, `~/.cargo`, a system prefix or a package
manager location, and never edits a shell profile.

For a manual trial without modifying a user installation, copy the binary into
a private temporary directory and remove that directory afterwards:

```sh
prefix=$(mktemp -d)
cp rewrite/target/release/ceek "$prefix/ceek"
"$prefix/ceek" --root "$prefix/root" build \
  rewrite/fixtures/falkirk/recipe.json rewrite/fixtures/falkirk/source
rm -rf "$prefix"
```

On macOS and Fedora the same commands apply; the platform, release, machine
and executable digest in the receipt identify the build under test. Keep the
receipt and built binary with the platform build record outside Git; do not
replace an operator's installed binary.

## Tests

From the repository root:

```sh
python3 -m unittest discover -s quality/rewrite -p test_releasecheck.py
```

The tests cover a successful offline round trip, stale/modified and forged
reports, a corrupt package layer, a wrong executable digest, a missing binary,
two independent clean installs, repeated runs producing the same normalized
receipt, and receipt revision binding. If no built binary is present, the test
builds the locked debug binary in `rewrite/` once.
