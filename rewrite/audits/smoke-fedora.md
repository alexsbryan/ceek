# Audit: clean-install rehearsal on Fedora (REVIEW-smoke-fedora)

Rehearsed on 2026-12-22 at lane commit
`5681205544aa2d2fe648ccf0b05871fba28105b4` (tree
`97fc7103330573b1b7d0dd96955bae8edb3b0953`), with a clean working tree
(`git status --porcelain` printed nothing). Paths start at the repository root.
In this file `<home>` stands for the builder's home folder and `<smoke>` for
the disposable directory `/tmp/ceek-smoke-fedora-5681205`.

**Verdict: the rehearsal passed, with one defect to repair before freeze.** The
locked release binary built on Fedora 45 x86_64. Run from a private copy in an
empty disposable directory, `quality/rewrite/releasecheck.py` exited 0 twice,
and the two receipts were byte-identical. Both damaged-package refusals and all
four modified or forged report refusals happened with the documented messages.
The README demo cases 1–4 gave the documented results from empty roots. The
binary wrote nothing to `HOME` or `TMPDIR` and needs only system glibc
libraries. **Defect 1:** the release executable embeds 177 absolute paths
under the builder's home folder. That leaks the account name into any
published binary and ties the digest to the builder's home path. One
remap flag removes all of them, and the smoke still passes (below).

**Scope.** This is a rehearsal on a lane commit. It is not the `REVIEW-pin`
candidate and cannot certify it. The final `build-fedora.toml` must repeat
these steps on the frozen source. No `cargo xtask gate` ran in this session
(the runner runs it at landing), so the root gate in the DONE.md release check
**never ran** here.

## Platform

| Item | Value |
| --- | --- |
| Distribution | Fedora Linux 45 (Workstation Edition) (`platform.freedesktop_os_release()`) |
| Kernel / machine | `Linux 7.3.8-300.fc45.x86_64 x86_64` (`uname -srm`) |
| libc | glibc 2.44 (`platform.libc_ver()`) |
| Toolchain | `rewrite/rust-toolchain.toml` channel 1.95.0; `cargo 1.95.0 (f2d3ce0bd 2026-03-21)`, host `x86_64-unknown-linux-gnu` |
| Python | 3.15.2, run with `-I` |
| Inputs (Git objects at HEAD) | `rewrite/Cargo.lock` blob `c7c782fb74f30fa0d0dd34787f6386e0d26b5e3f`; `rewrite/fixtures` tree `bc530d1c3e324198bd380d994a1c83fc0dfbabff`; `quality/rewrite/releasecheck.py` blob `ed87e0b5c6ac0d5ccddad746ca90493334bce27e` |

## Commands and results

1. **Locked release build.** `cd rewrite && cargo build --locked --release -p ceek`.
   There was no `rewrite/target` before the build. Result: `Finished release
   profile [optimized] target(s) in 37.48s`, exit 0. Afterwards
   `git status --porcelain` was empty, so the lockfile did not move.
2. **Digest.** `sha256sum rewrite/target/release/ceek` printed
   `e54ec52d48fe128e302ea3a02f3ecf726908e9547af8057bf462ec36cbb8589f`. The
   copy at `<smoke>/bin/ceek` had the same digest, the RELEASE.md Python
   one-liner agreed, and the size was 12141728 bytes. `file`: `ELF 64-bit LSB
   pie executable, x86-64, dynamically linked, interpreter
   /lib64/ld-linux-x86-64.so.2, BuildID[sha1]=be4fcb7f7e555255d2a3b64aa289df1566f2dafb,
   not stripped`.
3. **Disposable root.** A new empty `<smoke>` held a copy of the binary
   (`bin/ceek`), a copy of `rewrite/fixtures` and `quality/rewrite/releasecheck.py`
   in their repository layout (`src/`), and empty `home/`, `tmp/` and `demo/`.
   `git diff --no-index --stat` between each copy and the tree printed nothing.
   The driver's default fixtures resolve beside the copied module, so the run
   read no file from the worktree. `which -a ceek` found no ceek on the
   operator's PATH, and nothing was installed into PATH, `~/.local`,
   `~/.cargo` or a shell profile.
4. **Smoke, twice.** From the repository root, for `n` in 1 and 2:

   ```sh
   python3 -I <smoke>/src/quality/rewrite/releasecheck.py \
     --binary <smoke>/bin/ceek \
     --revision 5681205544aa2d2fe648ccf0b05871fba28105b4 \
     --expected-sha256 e54ec52d48fe128e302ea3a02f3ecf726908e9547af8057bf462ec36cbb8589f \
     --output <smoke>/receipt-$n.json
   ```

   Both runs exited 0 with empty stderr. `sha256sum` printed
   `1590f97162451e6a784d2fe8d4985193a4b8aa4418a1809733e26579ccfafb48` for both
   receipts. `grep -cE '/tmp/|/home/|ceek-releasecheck-'` found 0 matches, and
   no `/tmp/ceek-releasecheck-*` directory was left behind. The full
   normalized receipt is reproduced below.
5. **Driver tests.** `python3 -m unittest discover -s quality/rewrite -p test_releasecheck.py`
   ran against `rewrite/target/release/ceek`: `Ran 7 tests in 0.222s OK`.
   `setUpClass` and `test_two_independent_clean_installs` each run the full
   smoke, so the short time reflects the small fixtures and a release binary.
6. **Precondition refusals.** These came from a stdlib helper outside Git that
   calls the driver with `PATH=/usr/bin:/bin`, `HOME=<smoke>/home` and
   `TMPDIR=<smoke>/tmp`. Each exited 1 and left `<smoke>/tmp` empty, so no
   temporary root was created:
   - first digest hex digit changed: `refused: binary digest mismatch: expected 054ec52d…, got e54ec52d…`
   - missing path: `refused: binary not found: <smoke>/bin/missing`
   - copy with mode 0644: `refused: binary is not executable: <smoke>/bin/ceek-noexec`
   - 12-digit revision: `refused: revision must be 40 lowercase hexadecimal digits`
   - `verify_receipt(receipt-1, bin/ceek, 5681205…, expected_sha256=e54ec52d…)`
     accepted, and the same receipt under revision `0`×40 was refused:
     `receipt revision mismatch`.
7. **README demo, cases 1–4** ("Run the four cases with the pattern reader").
   The same helper ran the copied release binary in empty roots under
   `<smoke>/demo`, with the fixtures copy and the same three environment
   variables:
   - 1: `ask tram.cost` returned `£223,400` from `act-and-construction.md`.
     `rebuild` exit 0. `read` reopened `final construction cost to the council
     was therefore £223,400`. `check` returned `Reopened`/`Supported`. With the
     value changed to `£223,401`, `check` returned `Reopened`/`Contradicted`.
   - 2: `research first.json --step` gave `finished: false`, and `resume` gave
     `finished: true` with 5 claims. `reuse` exit 0. With the first root and
     run moved away, `second.json` on the saved root returned `tram.cost
     £223,400`, `tram.electric £88,500`, `tram.engineer Amelia Voss` and
     `tram.passengers 2,314,807`, all `CouldNotJudge`.
   - 3: Wessex build, pack and install into an empty root. `coin.material
     --value gold` gave `Stated` with the Coenwulf and Offa rows.
     `attribution.scholar --value Efe` gave `SearchedNotFound` over 20 examined
     sections.
   - 4: after the metadata-only build, `compare` gave `flagged: true,
     source_changed: true, answer_changed: false, state: needs-review` at
     revision `0be5c2e5…`. The old pin still reopened the same quote. After
     the original inputs were rebuilt, `compare` gave `flagged: false, state:
     current` at `5abbbbd9…`.
   - After all runs, `<smoke>/home` and `<smoke>/tmp` were empty.

## Path dependencies

These were read from the ELF headers with a stdlib parser, because `readelf`,
`objdump` and `ldd` were not permitted in this session. `readelf -d` and
`strings -a | grep "$HOME"` reproduce them.

- Interpreter `/lib64/ld-linux-x86-64.so.2`. `DT_NEEDED`: `libc.so.6`,
  `ld-linux-x86-64.so.2`, `libm.so.6`, `libgcc_s.so.1`. No `DT_RPATH`, no
  `DT_RUNPATH`. No dependency on the build tree, Homebrew or `/usr/local`.
- glibc symbol versions referenced go up to `GLIBC_2.34`, so the binary needs
  glibc 2.34 or later. Fedora 45 ships 2.44.
- At run time the binary needed no file outside its arguments. It ran with
  only `PATH`, `LC_ALL` and `LANG` (the driver's `_env`), or additionally with
  an empty `HOME`.
- **Embedded build paths (Defect 1).** 177 printable strings name `<home>`:
  153 under `<home>/.cargo/registry/` and 24 under `<home>/.rustup/`. Workspace
  crates appear by relative path, so the lane directory is not embedded. No
  string names `/tmp/`.

## Defects and advisories

1. **Repair before freeze: home-folder paths in the release executable.** Any
   published Fedora or macOS binary would reveal the builder's account name,
   which conflicts with AGENTS.md rule 1's private check applied to shipped
   bytes. The executable digest also depends on the builder's home path, so a
   second builder cannot reproduce `binary_sha256`.
   *Reproducer:* `strings -a rewrite/target/release/ceek | grep -c "$HOME"`
   printed 177.
   *Smallest correction, demonstrated here:*

   ```sh
   cd rewrite
   cargo build --locked --release -p ceek --target-dir <smoke>/target-remap \
     --config "build.rustflags=[\"--remap-path-prefix=$HOME=/home/builder\"]"
   ```

   This finished in 37.83s with digest
   `4d8fdd8af7e93f4d8f5ab35db0e3137902a5fe9b2bfd7173119b75a99b3c566c`, and the
   same scan found 0 home-folder strings. `releasecheck.py` passed on that
   binary. Its receipt with `.binary` deleted (`jq -S 'del(.binary)'`) was
   byte-identical to receipt 1 with `.binary` deleted, so behaviour did not
   change. The build command is fixed in `quality/rewrite/RELEASE.md` and
   `quality/rewrite/DONE.md`, outside this row, so the director decides where
   the flag lives. It could go in the RELEASE.md command or, without a literal
   home path, in a checked-in `rewrite/.cargo/config.toml`. Whichever is chosen,
   both platform builds must use it.
2. **Advisory: the receipt platform is too coarse for a glibc binary.**
   `platform` records only `Linux`, the kernel release and `x86_64`. The
   distribution, libc version and glibc floor are not in the receipt and are
   recorded only in this file. `build-fedora.toml` or the `matrix` row should
   carry them.
3. **Advisory: `--revision` is the caller's assertion.** The executable embeds
   no source revision: a byte search for `5681205` found nothing. The receipt
   binds a revision string to an executable digest, but nothing checks that
   the bytes came from that revision. Tying them is the `matrix` row's job
   (same source and executable hashes across platforms).
4. **Advisory: the forged-report needle is loose.** `releasecheck.py` accepts
   any stderr containing `replay` for the forged verdict. RELEASE.md names two
   messages. The observed message was exactly `run state does not match
   replay` for both commands.
5. **Not covered here.** There was no build from a fresh clone (the build used
   the lane worktree with its lockfile unchanged), no second-builder
   reproducibility test, no `cargo xtask gate` and no macOS run. There is no
   claim about the frozen candidate.

## Normalized receipt (`<smoke>/receipt-1.json`, identical to run 2)

```json
{
  "binary": {
    "bytes": 12141728,
    "name": "ceek",
    "sha256": "e54ec52d48fe128e302ea3a02f3ecf726908e9547af8057bf462ec36cbb8589f"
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
    "machine": "x86_64",
    "release": "7.3.8-300.fc45.x86_64",
    "system": "Linux"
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
