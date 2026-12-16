#!/usr/bin/env python3
"""lift-dr: copy the DR slice from upstream/ into the campaign, inserting the
provenance line after the SPDX header. Idempotent: skips files already
carrying the provenance line."""

import pathlib, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
UP = ROOT / "upstream"
COMMIT = "4b029d3d0"

# (upstream path, campaign path)
PAIRS = [
    # lift-dr leaves: host-kit (the RunLock slice: lib.rs verbatim; its nine
    # submodules are #[cfg(feature)]-gated and the campaign manifest enables
    # none, so the drop-slices compile out without touching the file) and
    # sovereign-time (the Tier-0 wall-clock leaf time.rs re-exports).
    ("shared/crates/host-kit/Cargo.toml", "crates/host-kit/Cargo.toml"),
    ("shared/crates/host-kit/src/lib.rs", "crates/host-kit/src/lib.rs"),
    ("shared/crates/sovereign-time/Cargo.toml", "crates/sovereign-time/Cargo.toml"),
    ("shared/crates/sovereign-time/src/lib.rs", "crates/sovereign-time/src/lib.rs"),
    # lift-dr: the oicp-types slice grows by the modules the loop's closure
    # names — error (contracts error.rs's InferenceError), completion
    # (CompletionRequest/Response/Speed/Depth/ProviderCapabilities),
    # requirements (ShardingPrivacy) + capability/scoring/manifest/ingest/
    # version (their closure).
    ("shared/crates/oicp-types/src/error.rs", "crates/oicp-types/src/error.rs"),
    ("shared/crates/oicp-types/src/version.rs", "crates/oicp-types/src/version.rs"),
    ("shared/crates/oicp-types/src/completion.rs", "crates/oicp-types/src/completion.rs"),
    ("shared/crates/oicp-types/src/requirements.rs", "crates/oicp-types/src/requirements.rs"),
    ("shared/crates/oicp-types/src/capability.rs", "crates/oicp-types/src/capability.rs"),
    ("shared/crates/oicp-types/src/scoring.rs", "crates/oicp-types/src/scoring.rs"),
    ("shared/crates/oicp-types/src/scoring/tests.rs", "crates/oicp-types/src/scoring/tests.rs"),
    ("shared/crates/oicp-types/src/manifest.rs", "crates/oicp-types/src/manifest.rs"),
    ("shared/crates/oicp-types/src/ingest.rs", "crates/oicp-types/src/ingest.rs"),
    # lift-dr: the sovereign-contracts slices the loop reaches — error,
    # egress, setup_config, slot_policy, traits (+ its cfg(test) fixtures,
    # observer, local_inference) and the types submodules the lifted items
    # name. types/mod.rs and daemon_wire.rs are module records: their
    # `pub mod`/`pub use` lines are trimmed to the lifted set (the trims are
    # named in this crate's manifest comment).
    ("shared/crates/sovereign-contracts/src/error.rs", "crates/sovereign-core/src/error.rs"),
    ("shared/crates/sovereign-contracts/src/egress.rs", "crates/sovereign-core/src/egress.rs"),
    ("shared/crates/sovereign-contracts/src/setup_config.rs", "crates/sovereign-core/src/setup_config.rs"),
    # setup_config.rs's own #[path] modules and test files (they ride with
    # the file: env_leg, present, served, and the three sibling test files;
    # setup_config_iroh is upstream's but is declared only behind the iroh
    # leg — it is not declared by the lifted file, so it does not land).
    ("shared/crates/sovereign-contracts/src/setup_config_env.rs", "crates/sovereign-core/src/setup_config_env.rs"),
    ("shared/crates/sovereign-contracts/src/setup_config_present.rs", "crates/sovereign-core/src/setup_config_present.rs"),
    ("shared/crates/sovereign-contracts/src/setup_config_served.rs", "crates/sovereign-core/src/setup_config_served.rs"),
    ("shared/crates/sovereign-contracts/src/tests/setup_config.rs", "crates/sovereign-core/src/tests/setup_config.rs"),
    ("shared/crates/sovereign-contracts/src/tests/setup_config_defaults.rs", "crates/sovereign-core/src/tests/setup_config_defaults.rs"),
    ("shared/crates/sovereign-contracts/src/tests/setup_config_daemon_url.rs", "crates/sovereign-core/src/tests/setup_config_daemon_url.rs"),
    ("shared/crates/sovereign-contracts/src/slot_policy.rs", "crates/sovereign-core/src/slot_policy.rs"),
    ("shared/crates/sovereign-contracts/src/traits.rs", "crates/sovereign-core/src/traits.rs"),
    ("shared/crates/sovereign-contracts/src/traits/fixtures.rs", "crates/sovereign-core/src/traits/fixtures.rs"),
    ("shared/crates/sovereign-contracts/src/observer.rs", "crates/sovereign-core/src/observer.rs"),
    ("shared/crates/sovereign-contracts/src/local_inference.rs", "crates/sovereign-core/src/local_inference.rs"),
    ("shared/crates/sovereign-contracts/src/types/mod.rs", "crates/sovereign-core/src/types/mod.rs"),
    ("shared/crates/sovereign-contracts/src/types/custody.rs", "crates/sovereign-core/src/types/custody.rs"),
    ("shared/crates/sovereign-contracts/src/types/search_privacy.rs", "crates/sovereign-core/src/types/search_privacy.rs"),
    ("shared/crates/sovereign-contracts/src/types/conversation.rs", "crates/sovereign-core/src/types/conversation.rs"),
    ("shared/crates/sovereign-contracts/src/types/epistemic.rs", "crates/sovereign-core/src/types/epistemic.rs"),
    ("shared/crates/sovereign-contracts/src/types/grounding_verdict.rs", "crates/sovereign-core/src/types/grounding_verdict.rs"),
    # routing carries Intent/Operation, which runtime/evidence.rs names.
    ("shared/crates/sovereign-contracts/src/types/routing.rs", "crates/sovereign-core/src/types/routing.rs"),
    ("shared/crates/sovereign-contracts/src/rebrand.rs", "crates/sovereign-core/src/rebrand.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire.rs", "crates/sovereign-core/src/daemon_wire.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/research.rs", "crates/sovereign-core/src/daemon_wire/research.rs"),
    # lift-dr: sovereign-core's own reached files — time (the sovereign-time
    # re-export), role, title (strip_thinking_response for the loop's query
    # derivation), the post-generation quote guard, and the DR loop itself.
    ("svrn/crates/sovereign-core/src/time.rs", "crates/sovereign-core/src/time.rs"),
    ("svrn/crates/sovereign-core/src/role.rs", "crates/sovereign-core/src/role.rs"),
    ("svrn/crates/sovereign-core/src/title.rs", "crates/sovereign-core/src/title.rs"),
    ("svrn/crates/sovereign-core/src/quote_verification.rs", "crates/sovereign-core/src/quote_verification.rs"),
    ("svrn/crates/sovereign-core/src/quote_verification/tests.rs", "crates/sovereign-core/src/quote_verification/tests.rs"),
    ("svrn/crates/sovereign-core/src/runtime/quote_surface.rs", "crates/sovereign-core/src/runtime/quote_surface.rs"),
    # The evidence-shape surface the verify path names (route resolution,
    # grounding filter, evidence shape, output budget).
    ("svrn/crates/sovereign-core/src/runtime/evidence.rs", "crates/sovereign-core/src/runtime/evidence.rs"),
    ("svrn/crates/sovereign-core/src/runtime/evidence/dominance_tests.rs", "crates/sovereign-core/src/runtime/evidence/dominance_tests.rs"),
]
# The 18 deep_research files.
DR = UP / "svrn/crates/sovereign-core/src/deep_research"
for f in sorted(DR.glob("*.rs")):
    PAIRS.append((str(f.relative_to(UP)), f"crates/sovereign-core/src/deep_research/{f.name}"))


def insert_provenance(text: str, up_path: str) -> str:
    line = f"// ported from commonwealth-ai {up_path}@{COMMIT}"
    if line in text:
        return text
    lines = text.split("\n")
    if lines and lines[0].startswith("// SPDX-License-Identifier:"):
        lines.insert(1, line)
    else:
        lines.insert(0, line)
    return "\n".join(lines)


def main() -> None:
    only = sys.argv[1] if len(sys.argv) > 1 else None
    for up, dst in PAIRS:
        if only and only not in up:
            continue
        src = UP / up
        dest = ROOT / dst
        dest.parent.mkdir(parents=True, exist_ok=True)
        if dest.exists():
            # One-shot copy: a destination already on disk is either adapted
            # (module-record trims, manifest seams) or identical to what this
            # script would write. Never clobber it on a re-run.
            print(f"{up} -> {dst} (kept: exists)")
            continue
        text = src.read_text()
        if dest.suffix == ".rs":
            text = insert_provenance(text, up)
        else:
            if f"ported from commonwealth-ai {up}@{COMMIT}" not in text:
                text = f"# ported from commonwealth-ai {up}@{COMMIT}\n" + text
        dest.write_text(text)
        print(f"{up} -> {dst}")
    print(f"total pairs: {len(PAIRS)}")


if __name__ == "__main__":
    main()
