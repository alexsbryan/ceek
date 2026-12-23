# Clean-install rehearsal on macOS (REVIEW-smoke-macos)

Tested revision: `5681205544aa2d2fe648ccf0b05871fba28105b4`, the lane HEAD
before this commit. The procedure is [RELEASE.md](../../quality/rewrite/RELEASE.md).
The bar is item 2 under "Architecture and release" in
[DONE.md](../../quality/rewrite/DONE.md).

**Result: the rehearsal passed, and two defects should be fixed before the freeze.**
The locked release binary installed, ran the offline demo and refused both
damage controls. It did this in a disposable empty root, with network access
blocked and no operator installation present. That makes this a rehearsal
only. It cannot certify the later pinned candidate. It writes no receipt under
`quality/rewrite/proofs/`, and the release check stays open until
`REVIEW-cert-*` runs on the frozen pin.

Everything ran offline on this machine. Nothing called a model or a service,
and nothing was downloaded. No product source changed. All scratch files went
into new `/tmp/ceek-smoke-macos-*` directories, and the helper scripts lived in
a separate scratch directory. The binary and raw receipts stay outside Git, as
RELEASE.md asks.

## Platform

| Item | Value |
| --- | --- |
| System | Darwin 27.2.0, `arm64` (Apple silicon, kernel `RELEASE_ARM64_T6020`) |
| Toolchain | `1.95.0-aarch64-apple-darwin` from `rewrite/rust-toolchain.toml`, rustc commit `59807616e1fa2540724bfbac14d7976d7e4a3860` (both read from strings embedded in the binary) |
| Binary | `rewrite/target/release/ceek`, 9,997,344 bytes |
| SHA-256 | `5d5efa4197b17339ec72e60845420ae9261a012907a7982baf9ccbf3b4b01ee1` |
| Dynamic libraries | `/usr/lib/dyld` (loader), `/usr/lib/libiconv.2.dylib`, `CoreFoundation.framework`, `/usr/lib/libSystem.B.dylib`. All ship with the OS. There is no `LC_RPATH` and no Homebrew or user-prefix library. |

## Commands

From the repository root:

```sh
cargo build --manifest-path rewrite/Cargo.toml --locked --release -p ceek
#   Finished `release` profile [optimized] in 27.05s
python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' \
  rewrite/target/release/ceek
#   5d5efa4197b17339ec72e60845420ae9261a012907a7982baf9ccbf3b4b01ee1
```

The documented `cd rewrite && cargo build ...` resolves to the same toolchain.
The root and `rewrite/` both pin `1.95.0`, and the binary embeds the
`1.95.0-aarch64-apple-darwin` toolchain path. I used the Python digest because
RELEASE.md's `shasum -a 256` was not available in this session.

The smoke ran once per disposable root. A new directory from
`tempfile.mkdtemp` held empty `tmp/` and `home/` subdirectories. A small driver
set only `PATH`, `TMPDIR=<root>/tmp` and `HOME=<root>/home`, then ran:

```sh
python3 -I quality/rewrite/releasecheck.py \
  --binary rewrite/target/release/ceek \
  --revision 5681205544aa2d2fe648ccf0b05871fba28105b4 \
  --expected-sha256 5d5efa4197b17339ec72e60845420ae9261a012907a7982baf9ccbf3b4b01ee1 \
  --output <root>/receipt-N.json
```

| Run | Condition | Exit | Receipt SHA-256 |
| --- | --- | ---: | --- |
| 1 | empty `TMPDIR` and `HOME` | 0 | `920b1295c63971b32bbda0bd480b6621caf4abdc121f0e6cba70099359964de9` |
| 2 | same, repeated | 0 | `920b1295…` (byte-identical) |
| 3 | same, under `sandbox-exec -p '(version 1)(allow default)(deny network*)'` | 0 | `920b1295…` (byte-identical) |

Run 3 is the offline proof. The same sandbox profile was first checked on a
planted probe. A Python `socket.connect(("127.0.0.1", 9))` under it failed with
`PermissionError` errno 1. So the profile really blocks connections, and the
smoke still passed with every connection blocked.

After every run, `tmp/` and `home/` were empty. The driver removed its
`ceek-releasecheck-*` directory and wrote nothing under `HOME`. The receipt
contains no `/tmp`, `/private`, `/var/folders`, home-directory or
`ceek-releasecheck-` path.

### Operator installation

`shutil.which("ceek")` found no `ceek` on `PATH`. There is no `ceek` in
`~/.cargo/bin`, `~/.local/bin`, `/usr/local/bin` or `/opt/homebrew/bin`. The
smoke runs only the binary named by `--binary`, and the child environment
carries no `HOME` (`releasecheck._env`). No operator installation existed to
use, and none was created.

### Manual trial from RELEASE.md

The binary was copied into a fresh `mkdtemp` prefix with an empty `HOME`. Then:

```sh
"$prefix/ceek" --root "$prefix/root" build rewrite/fixtures/falkirk/recipe.json rewrite/fixtures/falkirk/source
#   exit 0, falkirk revision 5abbbbd988f4fa34bc13320ae8fb7b403a112041bb8c7903aa4abe06b2be1e30
"$prefix/ceek" --root "$prefix/root" ask tram.cost
#   exit 0, £223,400 from act-and-construction.md
```

`HOME` was still empty afterwards, and the prefix was removed.

### Driver refusals

Each case ran against an empty `TMPDIR`. Every one exited 1 before creating any
temporary root, with nothing on stdout:

| Case | stderr |
| --- | --- |
| wrong digest (`0`×64) | `refused: binary digest mismatch: expected 000…0, got 5d5efa41…01ee1` |
| missing binary | `refused: binary not found: <root>/absent-ceek` |
| copy with mode 0644 | `refused: binary is not executable: <root>/noexec-ceek` |
| 12-digit revision | `refused: revision must be 40 lowercase hexadecimal digits` |

`verify_receipt(receipt, binary, rev)` accepted the receipt for the tested
revision and digest. For `0`×40 it refused with
`receipt revision mismatch: expected 000…0, got 5681205544aa…`.

### Driver tests

```sh
python3 -m unittest discover -s quality/rewrite -p test_releasecheck.py
#   Ran 7 tests ... OK
```

These are the planted failures for the controls below. They cover a corrupt
package layer, stale and forged reports, a wrong digest, a missing binary,
repeated runs and revision binding.

## Damage refusals

The values below are exact exit status and stderr, copied from the receipt.

| Control | Command | Exit | stderr |
| --- | --- | ---: | --- |
| Damaged package (`documents.parquet` replaced) | `verify-package` | 1 | `Error: document digest mismatch` / `Caused by: document digest mismatch` |
| Damaged package | `install` into a fresh root | 1 | same |
| Modified report (first quote changed) | `verify-run` | 1 | `Error: round 1 does not match replay` / `Caused by: round 1 does not match replay` |
| Modified report | `render-verified` | 1 | same |
| Forged report (verdict set to `Passed`) | `verify-run` | 1 | `Error: run state does not match replay` / `Caused by: run state does not match replay` |
| Forged report | `render-verified` | 1 | same |

## What the demo showed

- Falkirk built at revision `5abbbbd9…1e30`. `tram.cost` gave `£223,400`,
  cited at `act-and-construction.md` 1077–1138. The citation reopened as
  `Reopened`/`Supported`, and `read` returned the exact passage.
- The package verified read-only. Both clean roots, `clean-1` and `clean-2`,
  gave the same answer, citation hashes and examined set. The receipt records
  `independent_installs_equal` and `install_ask_matches` as true.
- Local research made 5 claims. `verify-run` replayed it, and
  `render-verified` rendered it with digest `954fc619…16c6`, pinned to the
  same snapshot. All 5 claims are `CouldNotJudge` with the reason "insufficient
  independent support". Each claim has one witness in a single-source fixture,
  so these are honest non-verdicts, not passes. The smoke exercises replay and
  refusal. It does not exercise a passed claim.
- Wessex built at `cce72647…bba7` and was packed, verified and reinstalled.
  Two gold `coin.material` rows came back. The scoped
  `attribution.scholar --value Efe` query returned `SearchedNotFound` over
  20 examined sections, with nothing missing.

## Defects to fix before the freeze

1. **The binary embeds the builder's home directory.** The release binary
   contains 272 absolute paths under the builder's home: 207 under
   `$HOME/.cargo/registry/src` and 65 under `$HOME/.rustup/toolchains`. They
   are panic and debug locations from dependencies and the standard library.
   The workspace path does not leak. The workspace's own crates appear as
   relative `crates/<name>/src/…`. Rebuilding a copy of `rewrite/` at
   `/tmp/ceek-smoke-macos-copy-*/rewrite` (with `--locked --offline --release`)
   gave the identical digest `5d5efa41…01ee1`.
   - Consequence: the executable hash is reproducible only by a builder with the
     same home path, and the shipped binary reveals the builder's account
     name. I inferred the hash dependence from the embedded strings and did not
     demonstrate it, because a build under a different home was not run.
   - Smallest correction: the director decides and documents it in RELEASE.md
     before the pin, because it changes the digest of every later build. One
     option is
     `RUSTFLAGS="--remap-path-prefix=$HOME/.cargo/registry/src=/cargo --remap-path-prefix=$HOME/.rustup=/rustup"`.
     Another is the equivalent `rewrite/.cargo/config.toml` entry.
2. **`--revision` is an unchecked label.** A full smoke with
   `--revision 0000000000000000000000000000000000000000` and the same binary
   exited 0 and gave a receipt with `status: passed` for revision `000…0`. The
   receipt binds the executable bytes, but it does not prove which source
   built them. `verify_receipt` only compares the label it was given.
   - Consequence: the `matrix` row and `REVIEW-cert-*` must tie revision to
     binary on their own. They can rebuild from the pinned tree and compare
     digests, which defect 1 makes depend on the builder. They can also record
     `git rev-parse HEAD` together with `git status --porcelain` being empty at
     build time.
   - Smallest correction: inside `releasecheck.py`, which `REVIEW-smoke-*` does
     not own, add an optional `--source DIR`. It would refuse unless
     `git -C DIR rev-parse HEAD` equals `--revision` and the tree under
     `rewrite/` is clean.

## What this rehearsal does not cover

- It does not certify the candidate. The tested commit is the lane HEAD, not
  the `REVIEW-pin` revision. `cargo xtask gate` was not run here, because the
  runner runs it at landing.
- Fedora is covered by `REVIEW-smoke-fedora`. This audit makes no claim for
  that platform or for an x86_64 Mac.
- The binary was not code-signed, notarized or quarantined. It ran unsigned
  and was built locally. Gatekeeper behaviour for a downloaded artifact was not
  tested.

## Normalized receipt (run 1)

This is the exact file written by `--output`. Its SHA-256 is
`920b1295c63971b32bbda0bd480b6621caf4abdc121f0e6cba70099359964de9`, and runs 2
and 3 were byte-identical.

```json
{
  "binary": {
    "bytes": 9997344,
    "name": "ceek",
    "sha256": "5d5efa4197b17339ec72e60845420ae9261a012907a7982baf9ccbf3b4b01ee1"
  },
  "evidence": {
    "check": {
      "citation": "Reopened",
      "support": "Supported"
    },
    "independent_installs_equal": true,
    "install_ask_matches": true,
    "read": {
      "custody": "Personal",
      "origin": "falkirk/act-and-construction.md",
      "quote": "final construction cost to the council was therefore \u00a3223,400",
      "text_hash": "d8d78e95632b816d2f1bddc95b69df8993d3faf890f742aa972aa2c3010b4945"
    },
    "render_verified": {
      "at": {
        "corpus": "falkirk",
        "revision": "5abbbbd988f4fa34bc13320ae8fb7b403a112041bb8c7903aa4abe06b2be1e30",
        "version": 1
      },
      "sha256": "954fc61931a4ec73bfa8e6688971be9c5df44d7ed50a45a0fc51bd96cdeb16c6",
      "verified": true
    },
    "verify_package": {
      "at": {
        "corpus": "falkirk",
        "revision": "5abbbbd988f4fa34bc13320ae8fb7b403a112041bb8c7903aa4abe06b2be1e30",
        "version": 1
      },
      "verified": true
    },
    "verify_run": {
      "at": {
        "corpus": "falkirk",
        "revision": "5abbbbd988f4fa34bc13320ae8fb7b403a112041bb8c7903aa4abe06b2be1e30",
        "version": 1
      },
      "claims": 5,
      "verified": true
    },
    "wessex_verify_package": {
      "at": {
        "corpus": "wessex",
        "revision": "cce72647a158c45bfbc38b6de3330981326e8fe7a318e92b5f905e72f229bba7",
        "version": 1
      },
      "verified": true
    }
  },
  "ids": {
    "build": {
      "corpus": "falkirk",
      "revision": "5abbbbd988f4fa34bc13320ae8fb7b403a112041bb8c7903aa4abe06b2be1e30",
      "version": 1
    },
    "citation": {
      "document": "act-and-construction.md",
      "end": 1138,
      "quote_hash": "c43d68a77a77ea543caca89560f811089596bc06149bbd0359724337da006180",
      "record_hash": "ff473eddf890f88ad4e727fefa240561bec09781cc1fc5eaf004b45580c2d588",
      "start": 1077
    },
    "installs": [
      {
        "answer": {
          "at": {
            "corpus": "falkirk",
            "revision": "5abbbbd988f4fa34bc13320ae8fb7b403a112041bb8c7903aa4abe06b2be1e30",
            "version": 1
          },
          "coverage": {
            "examined": [
              "act-and-construction.md",
              "cable-haulage-section.md",
              "early-ridership.md",
              "electrification-1906.md",
              "municipal-accounts.md"
            ],
            "missing": [],
            "reader": "declared-patterns/1",
            "scope": "All Markdown documents, declared tramway statements only"
          },
          "rows": [
            {
              "document": "act-and-construction.md",
              "end": 1138,
              "field": "tram.cost",
              "quote_hash": "c43d68a77a77ea543caca89560f811089596bc06149bbd0359724337da006180",
              "record_hash": "ff473eddf890f88ad4e727fefa240561bec09781cc1fc5eaf004b45580c2d588",
              "start": 1077,
              "subject": "Port Falkirk",
              "value": "\u00a3223,400"
            }
          ],
          "status": "Stated"
        },
        "at": {
          "corpus": "falkirk",
          "revision": "5abbbbd988f4fa34bc13320ae8fb7b403a112041bb8c7903aa4abe06b2be1e30",
          "version": 1
        },
        "label": "clean-1"
      },
      {
        "answer": {
          "at": {
            "corpus": "falkirk",
            "revision": "5abbbbd988f4fa34bc13320ae8fb7b403a112041bb8c7903aa4abe06b2be1e30",
            "version": 1
          },
          "coverage": {
            "examined": [
              "act-and-construction.md",
              "cable-haulage-section.md",
              "early-ridership.md",
              "electrification-1906.md",
              "municipal-accounts.md"
            ],
            "missing": [],
            "reader": "declared-patterns/1",
            "scope": "All Markdown documents, declared tramway statements only"
          },
          "rows": [
            {
              "document": "act-and-construction.md",
              "end": 1138,
              "field": "tram.cost",
              "quote_hash": "c43d68a77a77ea543caca89560f811089596bc06149bbd0359724337da006180",
              "record_hash": "ff473eddf890f88ad4e727fefa240561bec09781cc1fc5eaf004b45580c2d588",
              "start": 1077,
              "subject": "Port Falkirk",
              "value": "\u00a3223,400"
            }
          ],
          "status": "Stated"
        },
        "at": {
          "corpus": "falkirk",
          "revision": "5abbbbd988f4fa34bc13320ae8fb7b403a112041bb8c7903aa4abe06b2be1e30",
          "version": 1
        },
        "label": "clean-2"
      }
    ],
    "package": {
      "corpus": "falkirk",
      "revision": "5abbbbd988f4fa34bc13320ae8fb7b403a112041bb8c7903aa4abe06b2be1e30",
      "version": 1
    },
    "research": {
      "at": {
        "corpus": "falkirk",
        "revision": "5abbbbd988f4fa34bc13320ae8fb7b403a112041bb8c7903aa4abe06b2be1e30",
        "version": 1
      },
      "claims": [
        {
          "field": "tram.contract",
          "reason": "insufficient independent support",
          "subject": "Port Falkirk",
          "value": "\u00a3214,000",
          "verdict": "CouldNotJudge",
          "witnesses": [
            "d384a7a5ab5d4d14e8345a98130866601fd677c00f21ff64eb0001fd3cd8f422"
          ]
        },
        {
          "field": "tram.conversion",
          "reason": "insufficient independent support",
          "subject": "Port Falkirk",
          "value": "1 April 1907",
          "verdict": "CouldNotJudge",
          "witnesses": [
            "cf7b3360d0f3c5473a4c10a20eb44eb4720e31588922bdd9531d9803ab37f6a9"
          ]
        },
        {
          "field": "tram.cost",
          "reason": "insufficient independent support",
          "subject": "Port Falkirk",
          "value": "\u00a3223,400",
          "verdict": "CouldNotJudge",
          "witnesses": [
            "c43d68a77a77ea543caca89560f811089596bc06149bbd0359724337da006180"
          ]
        },
        {
          "field": "tram.incline",
          "reason": "insufficient independent support",
          "subject": "Port Falkirk",
          "value": "1,260",
          "verdict": "CouldNotJudge",
          "witnesses": [
            "31131424f3b176e47a35b2f7a425377baf03716e46ab281b5d985275b2c07446"
          ]
        },
        {
          "field": "tram.passengers",
          "reason": "insufficient independent support",
          "subject": "Port Falkirk",
          "value": "2,314,807",
          "verdict": "CouldNotJudge",
          "witnesses": [
            "650da6ac1a8498583c600ff1f9d593621b2b8395e958ccb705145574692beb01"
          ]
        }
      ],
      "gaps": []
    },
    "wessex": {
      "absent": {
        "at": {
          "corpus": "wessex",
          "revision": "cce72647a158c45bfbc38b6de3330981326e8fe7a318e92b5f905e72f229bba7",
          "version": 1
        },
        "coverage": {
          "examined": [
            "wessex-hoard.md#0001",
            "wessex-hoard.md#0002",
            "wessex-hoard.md#0003",
            "wessex-hoard.md#0004",
            "wessex-hoard.md#0005",
            "wessex-hoard.md#0006",
            "wessex-hoard.md#0007",
            "wessex-hoard.md#0008",
            "wessex-hoard.md#0009",
            "wessex-hoard.md#0010",
            "wessex-hoard.md#0011",
            "wessex-hoard.md#0012",
            "wessex-hoard.md#0013",
            "wessex-hoard.md#0014",
            "wessex-hoard.md#0015",
            "wessex-hoard.md#0016",
            "wessex-hoard.md#0017",
            "wessex-hoard.md#0018",
            "wessex-hoard.md#0019",
            "wessex-hoard.md#0020"
          ],
          "missing": [],
          "reader": "declared-patterns/1",
          "scope": "Catalogue material and dated scholars in attribution headings"
        },
        "rows": [],
        "status": "SearchedNotFound"
      },
      "build": {
        "corpus": "wessex",
        "revision": "cce72647a158c45bfbc38b6de3330981326e8fe7a318e92b5f905e72f229bba7",
        "version": 1
      },
      "gold": {
        "at": {
          "corpus": "wessex",
          "revision": "cce72647a158c45bfbc38b6de3330981326e8fe7a318e92b5f905e72f229bba7",
          "version": 1
        },
        "coverage": {
          "examined": [
            "wessex-hoard.md#0001",
            "wessex-hoard.md#0002",
            "wessex-hoard.md#0003",
            "wessex-hoard.md#0004",
            "wessex-hoard.md#0005",
            "wessex-hoard.md#0006",
            "wessex-hoard.md#0007",
            "wessex-hoard.md#0008",
            "wessex-hoard.md#0009",
            "wessex-hoard.md#0010",
            "wessex-hoard.md#0011",
            "wessex-hoard.md#0012",
            "wessex-hoard.md#0013",
            "wessex-hoard.md#0014",
            "wessex-hoard.md#0015",
            "wessex-hoard.md#0016",
            "wessex-hoard.md#0017",
            "wessex-hoard.md#0018",
            "wessex-hoard.md#0019",
            "wessex-hoard.md#0020"
          ],
          "missing": [],
          "reader": "declared-patterns/1",
          "scope": "Catalogue material and dated scholars in attribution headings"
        },
        "rows": [
          {
            "document": "wessex-hoard.md#0005",
            "end": 64,
            "field": "coin.material",
            "quote_hash": "3404e35f4e155558fe586a605143026883b28036698685b24ade85634ccfce10",
            "record_hash": "ed01d22d05eea4446ab9bf37904bf68bedd6669ac2f1af8c2502512aa8575b9e",
            "start": 0,
            "subject": "Coenwulf gold mancus, Wessex Down 5",
            "value": "gold"
          },
          {
            "document": "wessex-hoard.md#0004",
            "end": 69,
            "field": "coin.material",
            "quote_hash": "1818b9304b8992c22905ad85a47904fa42dff56a2c804874cd91a7bbe2baabd8",
            "record_hash": "d6353d6b88ac47b6eebfcb2316944ef631406b9bc8e13f207ff45bcdba2282ea",
            "start": 0,
            "subject": "Offa gold imitation dinar, Wessex Down 4",
            "value": "gold"
          }
        ],
        "status": "Stated"
      },
      "package": {
        "corpus": "wessex",
        "revision": "cce72647a158c45bfbc38b6de3330981326e8fe7a318e92b5f905e72f229bba7",
        "version": 1
      }
    }
  },
  "platform": {
    "machine": "arm64",
    "release": "27.2.0",
    "system": "Darwin"
  },
  "refusals": {
    "damaged_package": {
      "install": {
        "exit": 1,
        "message": "Error: document digest mismatch\n\nCaused by:\n    document digest mismatch"
      },
      "verify_package": {
        "exit": 1,
        "message": "Error: document digest mismatch\n\nCaused by:\n    document digest mismatch"
      }
    },
    "forged_report": {
      "render_verified": {
        "exit": 1,
        "message": "Error: run state does not match replay\n\nCaused by:\n    run state does not match replay"
      },
      "verify_run": {
        "exit": 1,
        "message": "Error: run state does not match replay\n\nCaused by:\n    run state does not match replay"
      }
    },
    "modified_report": {
      "render_verified": {
        "exit": 1,
        "message": "Error: round 1 does not match replay\n\nCaused by:\n    round 1 does not match replay"
      },
      "verify_run": {
        "exit": 1,
        "message": "Error: round 1 does not match replay\n\nCaused by:\n    round 1 does not match replay"
      }
    }
  },
  "revision": "5681205544aa2d2fe648ccf0b05871fba28105b4",
  "status": "passed",
  "version": 1
}
```
