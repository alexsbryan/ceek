#!/usr/bin/env python3
"""The port pairs: source path at a commonwealth-ai commit -> destination.

Filled as the port rows land at S1. The `port` gate refuses a lifted file
without a `ported from commonwealth-ai <path>@<commit>` line and a pair
here. The commit is named per file in the lifted file's own provenance
line; the lift-vocab rows landed at 4b029d3d0.

Provenance-line exceptions the pairs still record: a `tests/ui/*.rs`
compile-fail fixture carries the line TRAILING (a leading line would shift
its line numbers and break the `.stderr` golden), and a `.stderr` golden is
compared verbatim so its provenance lives here only.
"""

PAIRS: list[tuple[str, str]] = [
    # lift-vocab: kernel-types (the leaf below the leaf; understanding-vocab's
    # one workspace dep, lifted whole — the drop-list "lift the slices, not
    # the crates" row is about the DR/line-only crates; slicing this one
    # would have meant rewriting lifted files, which rule 1 forbids).
    ("shared/crates/kernel-types/Cargo.toml", "crates/kernel-types/Cargo.toml"),
    ("shared/crates/kernel-types/src/actor.rs", "crates/kernel-types/src/actor.rs"),
    ("shared/crates/kernel-types/src/alpn.rs", "crates/kernel-types/src/alpn.rs"),
    ("shared/crates/kernel-types/src/answer.rs", "crates/kernel-types/src/answer.rs"),
    ("shared/crates/kernel-types/src/attribution.rs", "crates/kernel-types/src/attribution.rs"),
    ("shared/crates/kernel-types/src/conformance.rs", "crates/kernel-types/src/conformance.rs"),
    ("shared/crates/kernel-types/src/custody.rs", "crates/kernel-types/src/custody.rs"),
    ("shared/crates/kernel-types/src/env_bridge.rs", "crates/kernel-types/src/env_bridge.rs"),
    ("shared/crates/kernel-types/src/hardware.rs", "crates/kernel-types/src/hardware.rs"),
    ("shared/crates/kernel-types/src/hash.rs", "crates/kernel-types/src/hash.rs"),
    ("shared/crates/kernel-types/src/ids.rs", "crates/kernel-types/src/ids.rs"),
    ("shared/crates/kernel-types/src/judgement.rs", "crates/kernel-types/src/judgement.rs"),
    ("shared/crates/kernel-types/src/lib.rs", "crates/kernel-types/src/lib.rs"),
    ("shared/crates/kernel-types/src/member.rs", "crates/kernel-types/src/member.rs"),
    ("shared/crates/kernel-types/src/origin.rs", "crates/kernel-types/src/origin.rs"),
    ("shared/crates/kernel-types/src/partition.rs", "crates/kernel-types/src/partition.rs"),
    ("shared/crates/kernel-types/src/quality/instruments.rs", "crates/kernel-types/src/quality/instruments.rs"),
    ("shared/crates/kernel-types/src/quality/mod.rs", "crates/kernel-types/src/quality/mod.rs"),
    ("shared/crates/kernel-types/src/quality/render.rs", "crates/kernel-types/src/quality/render.rs"),
    ("shared/crates/kernel-types/src/quality/triggers.rs", "crates/kernel-types/src/quality/triggers.rs"),
    ("shared/crates/kernel-types/src/sha256.rs", "crates/kernel-types/src/sha256.rs"),
    ("shared/crates/kernel-types/src/wire.rs", "crates/kernel-types/src/wire.rs"),
    ("shared/crates/kernel-types/tests/answer_reds.rs", "crates/kernel-types/tests/answer_reds.rs"),
    ("shared/crates/kernel-types/tests/judgement_reds.rs", "crates/kernel-types/tests/judgement_reds.rs"),
    ("shared/crates/kernel-types/tests/ui/answer_by_deserialize.rs", "crates/kernel-types/tests/ui/answer_by_deserialize.rs"),
    ("shared/crates/kernel-types/tests/ui/answer_by_deserialize.stderr", "crates/kernel-types/tests/ui/answer_by_deserialize.stderr"),
    ("shared/crates/kernel-types/tests/ui/answer_without_a_judgement.rs", "crates/kernel-types/tests/ui/answer_without_a_judgement.rs"),
    ("shared/crates/kernel-types/tests/ui/answer_without_a_judgement.stderr", "crates/kernel-types/tests/ui/answer_without_a_judgement.stderr"),
    ("shared/crates/kernel-types/tests/ui/citation_has_no_public_constructor.rs", "crates/kernel-types/tests/ui/citation_has_no_public_constructor.rs"),
    ("shared/crates/kernel-types/tests/ui/citation_has_no_public_constructor.stderr", "crates/kernel-types/tests/ui/citation_has_no_public_constructor.stderr"),
    ("shared/crates/kernel-types/tests/ui/citation_without_a_seal.rs", "crates/kernel-types/tests/ui/citation_without_a_seal.rs"),
    ("shared/crates/kernel-types/tests/ui/citation_without_a_seal.stderr", "crates/kernel-types/tests/ui/citation_without_a_seal.stderr"),
    ("shared/crates/kernel-types/tests/ui/draft_text_is_not_readable.rs", "crates/kernel-types/tests/ui/draft_text_is_not_readable.rs"),
    ("shared/crates/kernel-types/tests/ui/draft_text_is_not_readable.stderr", "crates/kernel-types/tests/ui/draft_text_is_not_readable.stderr"),
    ("shared/crates/kernel-types/tests/ui/harness_positive_control.rs", "crates/kernel-types/tests/ui/harness_positive_control.rs"),
    ("shared/crates/kernel-types/tests/ui/harness_positive_control.stderr", "crates/kernel-types/tests/ui/harness_positive_control.stderr"),
    ("shared/crates/kernel-types/tests/ui/judgement_by_struct_literal.rs", "crates/kernel-types/tests/ui/judgement_by_struct_literal.rs"),
    ("shared/crates/kernel-types/tests/ui/judgement_by_struct_literal.stderr", "crates/kernel-types/tests/ui/judgement_by_struct_literal.stderr"),
    ("shared/crates/kernel-types/tests/ui/judgement_failed_without_a_reason.rs", "crates/kernel-types/tests/ui/judgement_failed_without_a_reason.rs"),
    ("shared/crates/kernel-types/tests/ui/judgement_failed_without_a_reason.stderr", "crates/kernel-types/tests/ui/judgement_failed_without_a_reason.stderr"),
    ("shared/crates/kernel-types/tests/ui/judgement_never_ran_with_a_bare_string.rs", "crates/kernel-types/tests/ui/judgement_never_ran_with_a_bare_string.rs"),
    ("shared/crates/kernel-types/tests/ui/judgement_never_ran_with_a_bare_string.stderr", "crates/kernel-types/tests/ui/judgement_never_ran_with_a_bare_string.stderr"),
    ("shared/crates/kernel-types/tests/ui/judgement_verdict_is_not_assignable.rs", "crates/kernel-types/tests/ui/judgement_verdict_is_not_assignable.rs"),
    ("shared/crates/kernel-types/tests/ui/judgement_verdict_is_not_assignable.stderr", "crates/kernel-types/tests/ui/judgement_verdict_is_not_assignable.stderr"),
    ("shared/crates/kernel-types/tests/ui/non_shareable_evidence_in_a_peer_reply.rs", "crates/kernel-types/tests/ui/non_shareable_evidence_in_a_peer_reply.rs"),
    ("shared/crates/kernel-types/tests/ui/non_shareable_evidence_in_a_peer_reply.stderr", "crates/kernel-types/tests/ui/non_shareable_evidence_in_a_peer_reply.stderr"),
    ("shared/crates/kernel-types/tests/ui/reason_by_tuple_struct.rs", "crates/kernel-types/tests/ui/reason_by_tuple_struct.rs"),
    ("shared/crates/kernel-types/tests/ui/reason_by_tuple_struct.stderr", "crates/kernel-types/tests/ui/reason_by_tuple_struct.stderr"),
    # lift-vocab: understanding-vocab (the leaf itself).
    ("shared/crates/understanding-vocab/Cargo.toml", "crates/understanding-vocab/Cargo.toml"),
    ("shared/crates/understanding-vocab/src/articulation.rs", "crates/understanding-vocab/src/articulation.rs"),
    ("shared/crates/understanding-vocab/src/atoms/tests.rs", "crates/understanding-vocab/src/atoms/tests.rs"),
    ("shared/crates/understanding-vocab/src/atoms.rs", "crates/understanding-vocab/src/atoms.rs"),
    ("shared/crates/understanding-vocab/src/axis_catalog.rs", "crates/understanding-vocab/src/axis_catalog.rs"),
    ("shared/crates/understanding-vocab/src/canonical.rs", "crates/understanding-vocab/src/canonical.rs"),
    ("shared/crates/understanding-vocab/src/edges.rs", "crates/understanding-vocab/src/edges.rs"),
    ("shared/crates/understanding-vocab/src/lib.rs", "crates/understanding-vocab/src/lib.rs"),
    ("shared/crates/understanding-vocab/src/ontology/decl.rs", "crates/understanding-vocab/src/ontology/decl.rs"),
    ("shared/crates/understanding-vocab/src/ontology/derived.rs", "crates/understanding-vocab/src/ontology/derived.rs"),
    ("shared/crates/understanding-vocab/src/ontology/derived_tests.rs", "crates/understanding-vocab/src/ontology/derived_tests.rs"),
    ("shared/crates/understanding-vocab/src/ontology/limits.rs", "crates/understanding-vocab/src/ontology/limits.rs"),
    ("shared/crates/understanding-vocab/src/ontology/mod.rs", "crates/understanding-vocab/src/ontology/mod.rs"),
    ("shared/crates/understanding-vocab/src/ontology/navigation.rs", "crates/understanding-vocab/src/ontology/navigation.rs"),
    ("shared/crates/understanding-vocab/src/ontology/source.rs", "crates/understanding-vocab/src/ontology/source.rs"),
    ("shared/crates/understanding-vocab/src/ontology/tests/navigation.rs", "crates/understanding-vocab/src/ontology/tests/navigation.rs"),
    ("shared/crates/understanding-vocab/src/ontology/voices_tests.rs", "crates/understanding-vocab/src/ontology/voices_tests.rs"),
    ("shared/crates/understanding-vocab/src/read.rs", "crates/understanding-vocab/src/read.rs"),
    ("shared/crates/understanding-vocab/src/reading_formatters.rs", "crates/understanding-vocab/src/reading_formatters.rs"),
    ("shared/crates/understanding-vocab/src/reconciliation.rs", "crates/understanding-vocab/src/reconciliation.rs"),
    ("shared/crates/understanding-vocab/src/skeleton.rs", "crates/understanding-vocab/src/skeleton.rs"),
    ("shared/crates/understanding-vocab/src/stable_key.rs", "crates/understanding-vocab/src/stable_key.rs"),
    ("shared/crates/understanding-vocab/src/taxonomy.rs", "crates/understanding-vocab/src/taxonomy.rs"),
    ("shared/crates/understanding-vocab/tests/atoms_reds.rs", "crates/understanding-vocab/tests/atoms_reds.rs"),
    ("shared/crates/understanding-vocab/tests/ui/atoms_by_deserialize.rs", "crates/understanding-vocab/tests/ui/atoms_by_deserialize.rs"),
    ("shared/crates/understanding-vocab/tests/ui/atoms_by_deserialize.stderr", "crates/understanding-vocab/tests/ui/atoms_by_deserialize.stderr"),
    ("shared/crates/understanding-vocab/tests/ui/atoms_by_struct_literal.rs", "crates/understanding-vocab/tests/ui/atoms_by_struct_literal.rs"),
    ("shared/crates/understanding-vocab/tests/ui/atoms_by_struct_literal.stderr", "crates/understanding-vocab/tests/ui/atoms_by_struct_literal.stderr"),
    ("shared/crates/understanding-vocab/tests/ui/harness_positive_control.rs", "crates/understanding-vocab/tests/ui/harness_positive_control.rs"),
    ("shared/crates/understanding-vocab/tests/ui/harness_positive_control.stderr", "crates/understanding-vocab/tests/ui/harness_positive_control.stderr"),
    # lift-index: the leaves below corpus-index, lifted whole (the kernel-
    # types precedent: oplog and corpus-engine-yield are tier-0 leaves; oplog
    # is the type/writer pair, the fs writer split from the pure envelope).
    ("shared/crates/oplog-types/Cargo.toml", "crates/oplog-types/Cargo.toml"),
    ("shared/crates/oplog-types/src/lib.rs", "crates/oplog-types/src/lib.rs"),
    ("shared/crates/oplog/Cargo.toml", "crates/oplog/Cargo.toml"),
    ("shared/crates/oplog/src/lib.rs", "crates/oplog/src/lib.rs"),
    ("shared/crates/corpus-engine-yield/Cargo.toml", "crates/corpus-engine-yield/Cargo.toml"),
    ("shared/crates/corpus-engine-yield/src/lib.rs", "crates/corpus-engine-yield/src/lib.rs"),
    ("shared/crates/corpus-engine-yield/src/time.rs", "crates/corpus-engine-yield/src/time.rs"),
    # lift-index: the corpus-index store. The ingest_port/ family is dropped
    # (LIVE_INVENTORY decision 6) — with it Corpus's install-documents record,
    # whose types lived in ingest_port/daemon.rs (four methods + one test cut
    # from corpus.rs). embed_fn/embed_http/host/v1_models are deferred with
    # sovereign-contracts (51k; the inventory's "lift the slices, not the
    # crates") — no retained store module references them; their absence here
    # is the record of the cut. The lifted rows below mark the crate's own
    # surface; the four deferred files are NOT among them.
    ("shared/crates/corpus-index/Cargo.toml", "crates/corpus-index/Cargo.toml"),
    ("shared/crates/corpus-index/src/lib.rs", "crates/corpus-index/src/lib.rs"),
    ("shared/crates/corpus-index/src/chunkers.rs", "crates/corpus-index/src/chunkers.rs"),
    ("shared/crates/corpus-index/src/corpus.rs", "crates/corpus-index/src/corpus.rs"),
    ("shared/crates/corpus-index/src/enrichment_state.rs", "crates/corpus-index/src/enrichment_state.rs"),
    ("shared/crates/corpus-index/src/enrichment_state/tests.rs", "crates/corpus-index/src/enrichment_state/tests.rs"),
    ("shared/crates/corpus-index/src/error.rs", "crates/corpus-index/src/error.rs"),
    ("shared/crates/corpus-index/src/filters.rs", "crates/corpus-index/src/filters.rs"),
    ("shared/crates/corpus-index/src/freshness.rs", "crates/corpus-index/src/freshness.rs"),
    ("shared/crates/corpus-index/src/fs_source.rs", "crates/corpus-index/src/fs_source.rs"),
    ("shared/crates/corpus-index/src/fs_source/tests.rs", "crates/corpus-index/src/fs_source/tests.rs"),
    ("shared/crates/corpus-index/src/index/chunk_key.rs", "crates/corpus-index/src/index/chunk_key.rs"),
    ("shared/crates/corpus-index/src/index/create.rs", "crates/corpus-index/src/index/create.rs"),
    ("shared/crates/corpus-index/src/index/enrichment.rs", "crates/corpus-index/src/index/enrichment.rs"),
    ("shared/crates/corpus-index/src/index/evidence.rs", "crates/corpus-index/src/index/evidence.rs"),
    ("shared/crates/corpus-index/src/index/maintain.rs", "crates/corpus-index/src/index/maintain.rs"),
    ("shared/crates/corpus-index/src/index/mod.rs", "crates/corpus-index/src/index/mod.rs"),
    ("shared/crates/corpus-index/src/index/provenance.rs", "crates/corpus-index/src/index/provenance.rs"),
    ("shared/crates/corpus-index/src/index/read.rs", "crates/corpus-index/src/index/read.rs"),
    ("shared/crates/corpus-index/src/index/readiness.rs", "crates/corpus-index/src/index/readiness.rs"),
    ("shared/crates/corpus-index/src/index/rows.rs", "crates/corpus-index/src/index/rows.rs"),
    ("shared/crates/corpus-index/src/index/search.rs", "crates/corpus-index/src/index/search.rs"),
    ("shared/crates/corpus-index/src/index/tests/read_tests.rs", "crates/corpus-index/src/index/tests/read_tests.rs"),
    ("shared/crates/corpus-index/src/index/tests/texts_tests.rs", "crates/corpus-index/src/index/tests/texts_tests.rs"),
    ("shared/crates/corpus-index/src/index/texts.rs", "crates/corpus-index/src/index/texts.rs"),
    ("shared/crates/corpus-index/src/index/texts_holding.rs", "crates/corpus-index/src/index/texts_holding.rs"),
    ("shared/crates/corpus-index/src/index/write.rs", "crates/corpus-index/src/index/write.rs"),
    ("shared/crates/corpus-index/src/prompt.rs", "crates/corpus-index/src/prompt.rs"),
    ("shared/crates/corpus-index/src/recipe.rs", "crates/corpus-index/src/recipe.rs"),
    ("shared/crates/corpus-index/src/source.rs", "crates/corpus-index/src/source.rs"),
    ("shared/crates/corpus-index/src/stream_axes.rs", "crates/corpus-index/src/stream_axes.rs"),
    ("shared/crates/corpus-index/src/types.rs", "crates/corpus-index/src/types.rs"),
    ("shared/crates/corpus-index/tests/evidence_reds.rs", "crates/corpus-index/tests/evidence_reds.rs"),
    ("shared/crates/corpus-index/tests/ui/evidence_acquired_is_crate_private.rs", "crates/corpus-index/tests/ui/evidence_acquired_is_crate_private.rs"),
    ("shared/crates/corpus-index/tests/ui/evidence_acquired_is_crate_private.stderr", "crates/corpus-index/tests/ui/evidence_acquired_is_crate_private.stderr"),

    # lift-engine (first slice): the two leaves under the engine, lifted
    # whole. corpus-engine-sections is the regex-only detector leaf the
    # sectioned chunker re-exports at `chunkers::sectioned::*`;
    # corpus-engine-recipes is the data crate (PACKAGE keeps its corpus-
    # engine- name, five-programs-52) — the workspace-hack dep is dropped,
    # no hakari stub in the campaign workspace. The recipe/asset data tree
    # is a verbatim copy (include_str!/include_bytes! payloads, compared by
    # the crate's own tree tests); its pairs are generated below with the
    # same verbatim exception as the .stderr goldens — no provenance line
    # can be inserted into data a compile embeds byte-for-byte.
    ("shared/crates/corpus-engine-sections/Cargo.toml", "crates/corpus-engine-sections/Cargo.toml"),
    ("shared/crates/corpus-engine-sections/src/lib.rs", "crates/corpus-engine-sections/src/lib.rs"),
    ("shared/crates/corpus-engine-sections/src/strip.rs", "crates/corpus-engine-sections/src/strip.rs"),
    ("shared/crates/corpus-engine-sections/src/turns.rs", "crates/corpus-engine-sections/src/turns.rs"),
    ("ingest/crates/sovereign-recipes/Cargo.toml", "crates/corpus-engine-recipes/Cargo.toml"),
    ("ingest/crates/sovereign-recipes/src/lib.rs", "crates/corpus-engine-recipes/src/lib.rs"),
    # corpus-engine-recipes data tree, verbatim (see above).
    ("ingest/crates/sovereign-recipes/GETTING_STARTED.md", "crates/corpus-engine-recipes/GETTING_STARTED.md"),
    ("ingest/crates/sovereign-recipes/README.md", "crates/corpus-engine-recipes/README.md"),
    ("ingest/crates/sovereign-recipes/SCHEMA.md", "crates/corpus-engine-recipes/SCHEMA.md"),
    ("ingest/crates/sovereign-recipes/meshapp-registry.toml", "crates/corpus-engine-recipes/meshapp-registry.toml"),
    ("ingest/crates/sovereign-recipes/registry.toml", "crates/corpus-engine-recipes/registry.toml"),
    ("ingest/crates/sovereign-recipes/_assets/build_mailbox_providers.py", "crates/corpus-engine-recipes/_assets/build_mailbox_providers.py"),
    ("ingest/crates/sovereign-recipes/_assets/mailbox_providers.txt", "crates/corpus-engine-recipes/_assets/mailbox_providers.txt"),
    ("ingest/crates/sovereign-recipes/_templates/annotated/recipe.toml", "crates/corpus-engine-recipes/_templates/annotated/recipe.toml"),
    ("ingest/crates/sovereign-recipes/_templates/narrative-markdown/README.md", "crates/corpus-engine-recipes/_templates/narrative-markdown/README.md"),
    ("ingest/crates/sovereign-recipes/_templates/narrative-markdown/recipe.toml", "crates/corpus-engine-recipes/_templates/narrative-markdown/recipe.toml"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/contracts/recipe.toml", "crates/corpus-engine-recipes/_templates/ontology-v1/contracts/recipe.toml"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/due-diligence/recipe.toml", "crates/corpus-engine-recipes/_templates/ontology-v1/due-diligence/recipe.toml"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/engineering-org/recipe.toml", "crates/corpus-engine-recipes/_templates/ontology-v1/engineering-org/recipe.toml"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/governance/hosting.md", "crates/corpus-engine-recipes/_templates/ontology-v1/governance/hosting.md"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/governance/hosting.truth.json", "crates/corpus-engine-recipes/_templates/ontology-v1/governance/hosting.truth.json"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/governance/recipe.toml", "crates/corpus-engine-recipes/_templates/ontology-v1/governance/recipe.toml"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/literary/recipe.toml", "crates/corpus-engine-recipes/_templates/ontology-v1/literary/recipe.toml"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/materials-lab/recipe.toml", "crates/corpus-engine-recipes/_templates/ontology-v1/materials-lab/recipe.toml"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/numismatics/recipe.toml", "crates/corpus-engine-recipes/_templates/ontology-v1/numismatics/recipe.toml"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/patient-community/recipe.toml", "crates/corpus-engine-recipes/_templates/ontology-v1/patient-community/recipe.toml"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/product-support/recipe.toml", "crates/corpus-engine-recipes/_templates/ontology-v1/product-support/recipe.toml"),
    ("ingest/crates/sovereign-recipes/_templates/ontology-v1/research-notebook/recipe.toml", "crates/corpus-engine-recipes/_templates/ontology-v1/research-notebook/recipe.toml"),
    ("ingest/crates/sovereign-recipes/agent-sessions/recipe.toml", "crates/corpus-engine-recipes/agent-sessions/recipe.toml"),
    ("ingest/crates/sovereign-recipes/agent-sessions-atlas/recipe.toml", "crates/corpus-engine-recipes/agent-sessions-atlas/recipe.toml"),
    ("ingest/crates/sovereign-recipes/arch-principles/recipe.toml", "crates/corpus-engine-recipes/arch-principles/recipe.toml"),
    ("ingest/crates/sovereign-recipes/brothers-karamazov-book-1/recipe.toml", "crates/corpus-engine-recipes/brothers-karamazov-book-1/recipe.toml"),
    ("ingest/crates/sovereign-recipes/chaos-saltgrass/recipe.toml", "crates/corpus-engine-recipes/chaos-saltgrass/recipe.toml"),
    ("ingest/crates/sovereign-recipes/chaos-secret-agent/recipe.toml", "crates/corpus-engine-recipes/chaos-secret-agent/recipe.toml"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/Ostrom Summary.md", "crates/corpus-engine-recipes/climb-ostrom/Ostrom Summary.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/README.md", "crates/corpus-engine-recipes/climb-ostrom/README.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/climb-ostrom-golden.toml", "crates/corpus-engine-recipes/climb-ostrom/climb-ostrom-golden.toml"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/recipe.toml", "crates/corpus-engine-recipes/climb-ostrom/recipe.toml"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/README.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/README.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/check.sh", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/check.sh"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase1_system.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase1_system.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase1_system_terse.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase1_system_terse.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase1a_seed_system.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase1a_seed_system.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase1b_concept_coverage.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase1b_concept_coverage.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase1b_entity_coverage.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase1b_entity_coverage.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase3_claim_naming.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase3_claim_naming.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase3_entity_state_trajectory_naming.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase3_entity_state_trajectory_naming.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase3_event_thread_naming.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase3_event_thread_naming.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase3_question_naming.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase3_question_naming.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase3_relation_state_trajectory_naming.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase3_relation_state_trajectory_naming.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase6_classifier_system.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase6_classifier_system.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase6_holistic_system.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase6_holistic_system.md"),
    ("ingest/crates/sovereign-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase8_configuration.md", "crates/corpus-engine-recipes/climb-ostrom/prompt-workdir/philosophy_atlas/phase8_configuration.md"),
    ("ingest/crates/sovereign-recipes/codebase/recipe.toml", "crates/corpus-engine-recipes/codebase/recipe.toml"),
    ("ingest/crates/sovereign-recipes/conversations-anthropic/README.md", "crates/corpus-engine-recipes/conversations-anthropic/README.md"),
    ("ingest/crates/sovereign-recipes/conversations-anthropic/recipe.toml", "crates/corpus-engine-recipes/conversations-anthropic/recipe.toml"),
    ("ingest/crates/sovereign-recipes/conversations-chatgpt/README.md", "crates/corpus-engine-recipes/conversations-chatgpt/README.md"),
    ("ingest/crates/sovereign-recipes/conversations-chatgpt/recipe.toml", "crates/corpus-engine-recipes/conversations-chatgpt/recipe.toml"),
    ("ingest/crates/sovereign-recipes/crs_reports/recipe.toml", "crates/corpus-engine-recipes/crs_reports/recipe.toml"),
    ("ingest/crates/sovereign-recipes/email-archive/recipe.toml", "crates/corpus-engine-recipes/email-archive/recipe.toml"),
    ("ingest/crates/sovereign-recipes/enron-sample/README.md", "crates/corpus-engine-recipes/enron-sample/README.md"),
    ("ingest/crates/sovereign-recipes/enron-sample/recipe.toml", "crates/corpus-engine-recipes/enron-sample/recipe.toml"),
    ("ingest/crates/sovereign-recipes/enron-sample-multi-tiny/recipe.toml", "crates/corpus-engine-recipes/enron-sample-multi-tiny/recipe.toml"),
    ("ingest/crates/sovereign-recipes/enron-sample-multi-wide/recipe.toml", "crates/corpus-engine-recipes/enron-sample-multi-wide/recipe.toml"),
    ("ingest/crates/sovereign-recipes/enron-sample-onemailbox/recipe.toml", "crates/corpus-engine-recipes/enron-sample-onemailbox/recipe.toml"),
    ("ingest/crates/sovereign-recipes/enron-sample-tiny/recipe.toml", "crates/corpus-engine-recipes/enron-sample-tiny/recipe.toml"),
    ("ingest/crates/sovereign-recipes/federal-register-presidential/README.md", "crates/corpus-engine-recipes/federal-register-presidential/README.md"),
    ("ingest/crates/sovereign-recipes/federal-register-presidential/recipe.toml", "crates/corpus-engine-recipes/federal-register-presidential/recipe.toml"),
    ("ingest/crates/sovereign-recipes/federalist-starter/recipe.toml", "crates/corpus-engine-recipes/federalist-starter/recipe.toml"),
    ("ingest/crates/sovereign-recipes/gutenberg/recipe.toml", "crates/corpus-engine-recipes/gutenberg/recipe.toml"),
    ("ingest/crates/sovereign-recipes/gutenberg-work/recipe.toml", "crates/corpus-engine-recipes/gutenberg-work/recipe.toml"),
    ("ingest/crates/sovereign-recipes/maple-house/maple-house.md", "crates/corpus-engine-recipes/maple-house/maple-house.md"),
    ("ingest/crates/sovereign-recipes/maple-house/recipe.toml", "crates/corpus-engine-recipes/maple-house/recipe.toml"),
    ("ingest/crates/sovereign-recipes/maple-house/truth.json", "crates/corpus-engine-recipes/maple-house/truth.json"),
    ("ingest/crates/sovereign-recipes/olc-opinions/README.md", "crates/corpus-engine-recipes/olc-opinions/README.md"),
    ("ingest/crates/sovereign-recipes/olc-opinions/recipe.toml", "crates/corpus-engine-recipes/olc-opinions/recipe.toml"),
    ("ingest/crates/sovereign-recipes/openalex/recipe.toml", "crates/corpus-engine-recipes/openalex/recipe.toml"),
    ("ingest/crates/sovereign-recipes/proxy-company/recipe.toml", "crates/corpus-engine-recipes/proxy-company/recipe.toml"),
    ("ingest/crates/sovereign-recipes/scotus-opinions/README.md", "crates/corpus-engine-recipes/scotus-opinions/README.md"),
    ("ingest/crates/sovereign-recipes/scotus-opinions/recipe.toml", "crates/corpus-engine-recipes/scotus-opinions/recipe.toml"),
    ("ingest/crates/sovereign-recipes/sec-filings-company/recipe.toml", "crates/corpus-engine-recipes/sec-filings-company/recipe.toml"),
    ("ingest/crates/sovereign-recipes/sec-filings-company/prereg/aapl-fabrication-set.toml", "crates/corpus-engine-recipes/sec-filings-company/prereg/aapl-fabrication-set.toml"),
    ("ingest/crates/sovereign-recipes/sec-filings-company/prereg/aapl-fy2025.toml", "crates/corpus-engine-recipes/sec-filings-company/prereg/aapl-fy2025.toml"),
    ("ingest/crates/sovereign-recipes/sep/RUNBOOK_VAST.md", "crates/corpus-engine-recipes/sep/RUNBOOK_VAST.md"),
    ("ingest/crates/sovereign-recipes/sep/recipe.toml", "crates/corpus-engine-recipes/sep/recipe.toml"),
    ("ingest/crates/sovereign-recipes/sep/pipelines/sep-core-v1.toml", "crates/corpus-engine-recipes/sep/pipelines/sep-core-v1.toml"),
    ("ingest/crates/sovereign-recipes/sf-assessor-roll/recipe.toml", "crates/corpus-engine-recipes/sf-assessor-roll/recipe.toml"),
    ("ingest/crates/sovereign-recipes/stackexchange/recipe.toml", "crates/corpus-engine-recipes/stackexchange/recipe.toml"),
    ("ingest/crates/sovereign-recipes/stackexchange-knowledge/recipe.toml", "crates/corpus-engine-recipes/stackexchange-knowledge/recipe.toml"),
    ("ingest/crates/sovereign-recipes/system-overview/recipe.toml", "crates/corpus-engine-recipes/system-overview/recipe.toml"),
    ("ingest/crates/sovereign-recipes/uap-blue-book/recipe.toml", "crates/corpus-engine-recipes/uap-blue-book/recipe.toml"),
    ("ingest/crates/sovereign-recipes/uap-blue-book-index/recipe.toml", "crates/corpus-engine-recipes/uap-blue-book-index/recipe.toml"),
    ("ingest/crates/sovereign-recipes/uap-blue-book-scans/recipe.toml", "crates/corpus-engine-recipes/uap-blue-book-scans/recipe.toml"),
    ("ingest/crates/sovereign-recipes/us-code/README.md", "crates/corpus-engine-recipes/us-code/README.md"),
    ("ingest/crates/sovereign-recipes/us-code/recipe.toml", "crates/corpus-engine-recipes/us-code/recipe.toml"),
    ("ingest/crates/sovereign-recipes/wessex-hoard/recipe.toml", "crates/corpus-engine-recipes/wessex-hoard/recipe.toml"),
    ("ingest/crates/sovereign-recipes/wessex-hoard/truth.json", "crates/corpus-engine-recipes/wessex-hoard/truth.json"),
    ("ingest/crates/sovereign-recipes/wessex-hoard/wessex-hoard.md", "crates/corpus-engine-recipes/wessex-hoard/wessex-hoard.md"),
    ("ingest/crates/sovereign-recipes/wikipedia/recipe.toml", "crates/corpus-engine-recipes/wikipedia/recipe.toml"),
    ("ingest/crates/sovereign-recipes/wikipedia/data/vital_articles_l1.txt", "crates/corpus-engine-recipes/wikipedia/data/vital_articles_l1.txt"),
    ("ingest/crates/sovereign-recipes/wikipedia/data/vital_articles_l2.txt", "crates/corpus-engine-recipes/wikipedia/data/vital_articles_l2.txt"),
    ("ingest/crates/sovereign-recipes/wikipedia/data/vital_articles_l3.txt", "crates/corpus-engine-recipes/wikipedia/data/vital_articles_l3.txt"),
    ("ingest/crates/sovereign-recipes/wikipedia/data/vital_articles_l4.txt", "crates/corpus-engine-recipes/wikipedia/data/vital_articles_l4.txt"),
    ("ingest/crates/sovereign-recipes/wikipedia/data/vital_articles_l5.txt", "crates/corpus-engine-recipes/wikipedia/data/vital_articles_l5.txt"),
    ("ingest/crates/sovereign-recipes/wikipedia/scripts/build_pageview_ranks.py", "crates/corpus-engine-recipes/wikipedia/scripts/build_pageview_ranks.py"),
    ("ingest/crates/sovereign-recipes/wikipedia/scripts/build_vital_articles.py", "crates/corpus-engine-recipes/wikipedia/scripts/build_vital_articles.py"),
    ("ingest/crates/sovereign-recipes/wikipedia/scripts/build_vital_articles_tiered.py", "crates/corpus-engine-recipes/wikipedia/scripts/build_vital_articles_tiered.py"),
    ("ingest/crates/sovereign-recipes/wikipedia-article/recipe.toml", "crates/corpus-engine-recipes/wikipedia-article/recipe.toml"),
    ("ingest/crates/sovereign-recipes/wikipedia-catalog/recipe.toml", "crates/corpus-engine-recipes/wikipedia-catalog/recipe.toml"),
    ("ingest/crates/sovereign-recipes/wikipedia-catalog/scripts/build_catalog.py", "crates/corpus-engine-recipes/wikipedia-catalog/scripts/build_catalog.py"),
    ("ingest/crates/sovereign-recipes/wikipedia-newsworthy/recipe.toml", "crates/corpus-engine-recipes/wikipedia-newsworthy/recipe.toml"),
    ("ingest/crates/sovereign-recipes/wikipedia-simple/recipe.toml", "crates/corpus-engine-recipes/wikipedia-simple/recipe.toml"),

    # lift-engine (first slice): the engine's chunk/filter/recipe-source
    # vocabulary — the simple five chunkers (semantic/threaded/portal are
    # pass packs, not core), all six filters plus the pipeline loader, the
    # extractors' shared vocabulary (the 34 format families are lift-
    # source's), the recipe-definition ports over the data leaf, and the
    # schema descriptor embed. The snapshot family and the recipe family
    # landed in later lift-engine sessions (their tables follow); registry,
    # recipe_install/templates/tester/corpus_fields and the engine/ directory
    # remain — their closure crosses lift-source (extractor configs; decision
    # 7 splits those to the source packs) and lift-reader (enrichment).
    # The two seam files, paired like every earlier row's (the manifest is
    # rewired to the campaign workspace; lib.rs is the campaign's own module
    # record — both carry the provenance line, not upstream's body).
    ("ingest/crates/corpus-engine/Cargo.toml", "crates/corpus-engine/Cargo.toml"),
    ("ingest/crates/corpus-engine/src/lib.rs", "crates/corpus-engine/src/lib.rs"),
    ("ingest/crates/corpus-engine/src/error.rs", "crates/corpus-engine/src/error.rs"),
    ("ingest/crates/corpus-engine/src/extractors/mod.rs", "crates/corpus-engine/src/extractors/mod.rs"),
    ("ingest/crates/corpus-engine/src/chunkers/mod.rs", "crates/corpus-engine/src/chunkers/mod.rs"),
    ("ingest/crates/corpus-engine/src/chunkers/fixed.rs", "crates/corpus-engine/src/chunkers/fixed.rs"),
    ("ingest/crates/corpus-engine/src/chunkers/paragraph.rs", "crates/corpus-engine/src/chunkers/paragraph.rs"),
    ("ingest/crates/corpus-engine/src/chunkers/passthrough.rs", "crates/corpus-engine/src/chunkers/passthrough.rs"),
    ("ingest/crates/corpus-engine/src/chunkers/sectioned.rs", "crates/corpus-engine/src/chunkers/sectioned.rs"),
    ("ingest/crates/corpus-engine/src/chunkers/sentence.rs", "crates/corpus-engine/src/chunkers/sentence.rs"),
    ("ingest/crates/corpus-engine/src/filters/mod.rs", "crates/corpus-engine/src/filters/mod.rs"),
    ("ingest/crates/corpus-engine/src/filters/assets.rs", "crates/corpus-engine/src/filters/assets.rs"),
    ("ingest/crates/corpus-engine/src/filters/boilerplate.rs", "crates/corpus-engine/src/filters/boilerplate.rs"),
    ("ingest/crates/corpus-engine/src/filters/knowledge_density.rs", "crates/corpus-engine/src/filters/knowledge_density.rs"),
    ("ingest/crates/corpus-engine/src/filters/loader.rs", "crates/corpus-engine/src/filters/loader.rs"),
    ("ingest/crates/corpus-engine/src/filters/pageview_rank.rs", "crates/corpus-engine/src/filters/pageview_rank.rs"),
    ("ingest/crates/corpus-engine/src/filters/title_list.rs", "crates/corpus-engine/src/filters/title_list.rs"),
    ("ingest/crates/corpus-engine/src/recipe_source.rs", "crates/corpus-engine/src/recipe_source.rs"),
    ("ingest/crates/corpus-engine/src/recipe_source/bundled.rs", "crates/corpus-engine/src/recipe_source/bundled.rs"),
    ("ingest/crates/corpus-engine/src/recipe_schema.rs", "crates/corpus-engine/src/recipe_schema.rs"),
    # Verbatim data embed, compared byte-for-byte (like the .stderr goldens):
    # the descriptor is regenerated against recipe.rs by tests/recipe_schema.rs
    # upstream; provenance lives here only.
    ("ingest/crates/corpus-engine/schema/recipe_schema_descriptor.json",
     "crates/corpus-engine/schema/recipe_schema_descriptor.json"),

    # lift-engine (the snapshot slice, commit 51b8925): the prebuilt-snapshot
    # format, the ONE restore-acceptance decision and the restorer, plus the
    # corpus/types/engine seam records and the inherited snapshot_restore_e2e
    # test. Pairs recorded here after the fact — the slice landed without its
    # table rows (found 2026-10-21, the recipe-hub session); the files carry
    # their provenance lines. snapshot_meta.rs rides snapshot.rs's #[path]
    # record upstream, so its pair names the same source file. embed_quirks
    # is NOT upstream OICP protocol: it is the sovereign-contracts
    # embed-input table (not a campaign crate; LIVE_INVENTORY §2 "lift the
    # slices, not the crates"), landed in oicp-types because both consumers
    # already name that crate.
    ("ingest/crates/corpus-engine/src/snapshot.rs", "crates/corpus-engine/src/snapshot.rs"),
    ("ingest/crates/corpus-engine/src/snapshot_compat.rs", "crates/corpus-engine/src/snapshot_compat.rs"),
    ("ingest/crates/corpus-engine/src/snapshot_restore.rs", "crates/corpus-engine/src/snapshot_restore.rs"),
    ("ingest/crates/corpus-engine/src/snapshot_meta.rs", "crates/corpus-engine/src/snapshot_meta.rs"),
    ("ingest/crates/corpus-engine/src/corpus.rs", "crates/corpus-engine/src/corpus.rs"),
    ("ingest/crates/corpus-engine/src/types.rs", "crates/corpus-engine/src/types.rs"),
    ("ingest/crates/corpus-engine/src/engine/mod.rs", "crates/corpus-engine/src/engine/mod.rs"),
    ("ingest/crates/corpus-engine/src/engine/ingest_prebuilt.rs", "crates/corpus-engine/src/engine/ingest_prebuilt.rs"),
    ("ingest/crates/corpus-engine/tests/main.rs", "crates/corpus-engine/tests/main.rs"),
    ("ingest/crates/corpus-engine/tests/main/snapshot_restore_e2e.rs", "crates/corpus-engine/tests/main/snapshot_restore_e2e.rs"),
    ("shared/crates/sovereign-contracts/src/embed_quirks.rs", "crates/oicp-types/src/embed_quirks.rs"),

    # lift-engine (the recipe-hub slice): the recipe schema, its parsing/
    # documents/ontology family, the enrichment and index module records the
    # recipe names, the two recipe-facing serde shapes in extractors, and the
    # oicp-types transcript module the [[document]] format rule reads. Seams,
    # each named at the site: the four extractor-const serde defaults in
    # recipe.rs stand as named literals until lift-source (decision 7);
    # recipe_parsing's check_enrichment_type/check_enrichment_domain and
    # recipe.rs's produces_enriched_atoms are cut with the pass contract
    # (lift-reader); recipe_ontology's resolve_defaults::supply and its tests
    # are cut with lift-atlas/lift-reader/lift-build (the doc-comment record
    # names the four upstream imports, one of which — EntityType::NAMED — is
    # the dropped v2 pipeline). index.rs and enrichment/{mod,ontology,
    # pipeline}.rs are flattened records of upstream directories (the source
    # pair names the upstream file whose record each carries); the docs/ and
    # .md schema_doc embeds are verbatim (include_str!, like the .stderr
    # goldens — provenance lives here only).
    ("ingest/crates/corpus-engine/src/index/mod.rs", "crates/corpus-engine/src/index.rs"),
    ("ingest/crates/corpus-engine/src/index/field_skeleton.rs", "crates/corpus-engine/src/index/field_skeleton.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/mod.rs", "crates/corpus-engine/src/enrichment/mod.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/ontology/mod.rs", "crates/corpus-engine/src/enrichment/ontology.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/configurable_atlas.rs", "crates/corpus-engine/src/enrichment/pipeline.rs"),
    ("ingest/crates/corpus-engine/src/extractors/column_aware.rs", "crates/corpus-engine/src/extractors/column_aware.rs"),
    ("ingest/crates/corpus-engine/src/recipe.rs", "crates/corpus-engine/src/recipe.rs"),
    ("ingest/crates/corpus-engine/src/recipe_parsing.rs", "crates/corpus-engine/src/recipe_parsing.rs"),
    ("ingest/crates/corpus-engine/src/recipe_documents.rs", "crates/corpus-engine/src/recipe_documents.rs"),
    ("ingest/crates/corpus-engine/src/recipe_documents_tests.rs", "crates/corpus-engine/src/recipe_documents_tests.rs"),
    ("ingest/crates/corpus-engine/src/recipe_ontology/mod.rs", "crates/corpus-engine/src/recipe_ontology/mod.rs"),
    ("ingest/crates/corpus-engine/src/recipe_ontology/language.rs", "crates/corpus-engine/src/recipe_ontology/language.rs"),
    ("ingest/crates/corpus-engine/src/recipe_ontology/lifecycle.rs", "crates/corpus-engine/src/recipe_ontology/lifecycle.rs"),
    ("ingest/crates/corpus-engine/src/recipe_ontology/resolve_defaults.rs", "crates/corpus-engine/src/recipe_ontology/resolve_defaults.rs"),
    ("ingest/crates/corpus-engine/src/recipe_ontology/language/tests.rs", "crates/corpus-engine/src/recipe_ontology/language/tests.rs"),
    ("ingest/crates/corpus-engine/src/recipe_ontology/docs/v0.md", "crates/corpus-engine/src/recipe_ontology/docs/v0.md"),
    ("ingest/crates/corpus-engine/src/recipe_ontology/docs/v1.md", "crates/corpus-engine/src/recipe_ontology/docs/v1.md"),
    ("shared/crates/oicp-types/src/transcript.rs", "crates/oicp-types/src/transcript.rs"),
    ("ingest/crates/corpus-engine/tests/main/source_tree.rs", "crates/corpus-engine/tests/main/source_tree.rs"),
    ("ingest/crates/corpus-engine/tests/main/recipe_back_compat.rs", "crates/corpus-engine/tests/main/recipe_back_compat.rs"),
    ("ingest/crates/corpus-engine/tests/main/svrn_recipe_shapes.rs", "crates/corpus-engine/tests/main/svrn_recipe_shapes.rs"),

    # lift-engine (the registry slice): the RecipeRegistry catalog, its write
    # half (recipe_install), and the ontology-template catalog. Seams, each
    # named at the site: registry's default_local_recipes_dir is cut — it
    # reached the sovereign-contracts leaf's rebrand::svrnmesh_root()
    # host-path derivation, whose callers are the dropped host CLIs; it
    # returns with the rows that carry a host. recipe_templates lands whole;
    # its inherited integration test (tests/main/recipe_templates.rs) is cut
    # with the engine slice (it validates through
    # testing::validate_recipe_offline, and `testing` lands with the engine).
    # recipe_corpus_fields and recipe_tester stay with the engine slice: the
    # first's check entry is CorpusEngine::recipe_extractor and it reads
    # stamps through enrichment::atlas::read_stamp (lift-reader); the second
    # adapts the engine to the sovereign-contracts recipe::testing contract.
    ("ingest/crates/corpus-engine/src/registry.rs", "crates/corpus-engine/src/registry.rs"),
    ("ingest/crates/corpus-engine/src/recipe_install.rs", "crates/corpus-engine/src/recipe_install.rs"),
    ("ingest/crates/corpus-engine/src/recipe_templates.rs", "crates/corpus-engine/src/recipe_templates.rs"),

    # lift-engine (the engine-vocabulary slice): the ingest-port DATA
    # vocabulary returns to corpus-index at its historical path — decision 6
    # drops the port CONTRACT (the IngestPort traits and the test doubles),
    # not the data the engine's files name; the trait half of daemon.rs and
    # every other port family stay dropped. IngestProgress is ported from
    # the sovereign-contracts wire (not a campaign crate; the module's note
    # names its re-home row — the line's wire crate, LIFT_PLAN L2). On the
    # vocabulary corpus-engine lands progress, text_store and the ingest
    # loop's clean leaves. Cuts, each named at the site:
    # ingest_helpers::mark_complete_shards (reads the shard tags through
    # extractors::wikipedia_jsonl — lift-source), the text-store merge test
    # (it drove carry_texts through sharding::merge_shards — the sharding
    # drop), recipe_corpus_fields and recipe_tester (lift-reader /
    # the sovereign-contracts recipe::testing contract over
    # CorpusEngine::test_recipe).
    ("shared/crates/corpus-index/src/ingest_port.rs", "crates/corpus-index/src/ingest_port.rs"),
    ("shared/crates/corpus-index/src/ingest_port/cancel.rs", "crates/corpus-index/src/ingest_port/cancel.rs"),
    ("shared/crates/corpus-index/src/ingest_port/daemon.rs", "crates/corpus-index/src/ingest_port/daemon.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/ingest.rs", "crates/corpus-index/src/ingest_port/ingest_progress.rs"),
    ("ingest/crates/corpus-engine/src/progress.rs", "crates/corpus-engine/src/progress.rs"),
    ("ingest/crates/corpus-engine/src/text_store.rs", "crates/corpus-engine/src/text_store.rs"),
    ("ingest/crates/corpus-engine/src/text_store_tests.rs", "crates/corpus-engine/src/text_store_tests.rs"),
    ("ingest/crates/corpus-engine/src/engine/cancel.rs", "crates/corpus-engine/src/engine/cancel.rs"),
    ("ingest/crates/corpus-engine/src/engine/document_ledger.rs", "crates/corpus-engine/src/engine/document_ledger.rs"),
    ("ingest/crates/corpus-engine/src/engine/ingest_document.rs", "crates/corpus-engine/src/engine/ingest_document.rs"),
    ("ingest/crates/corpus-engine/src/engine/ingest_helpers.rs", "crates/corpus-engine/src/engine/ingest_helpers.rs"),
    ("ingest/crates/corpus-engine/src/engine/article_stats.rs", "crates/corpus-engine/src/engine/article_stats.rs"),
    ("ingest/crates/corpus-engine/src/engine/yield_gate.rs", "crates/corpus-engine/src/engine/yield_gate.rs"),
    # lift-engine (the engine-ingest slice, as-found): sessions 10/11 ported
    # the ingest family and lost their turns uncommitted (10: a provider
    # timeout; 11: the /tmp external-directory ask, fixed in ralph settings
    # 723c219), so the director session committed the files exactly as
    # found. They are NOT yet declared in engine/mod.rs — the record there
    # is the authority, and these compile-into-nothing until the
    # CorpusEngine struct lands; the seams cut into them (ingest.rs's
    # dropped normalize_content import, ingest_factories's slice to the
    # landed acquirer vocabulary) are the sessions' work, not verbatim
    # copies. (install_vocab.rs, a second destination of ingest_port/daemon.rs,
    # was removed by port-ingest-port: daemon.rs is whole again.)
    ("ingest/crates/corpus-engine/src/engine/ingest.rs", "crates/corpus-engine/src/engine/ingest.rs"),
    ("ingest/crates/corpus-engine/src/engine/ingest_factories.rs", "crates/corpus-engine/src/engine/ingest_factories.rs"),
    ("ingest/crates/corpus-engine/src/engine/expand.rs", "crates/corpus-engine/src/engine/expand.rs"),
    ("ingest/crates/corpus-engine/src/engine/install_prep.rs", "crates/corpus-engine/src/engine/install_prep.rs"),

    # lift-evidence: the Evidence core — the two shared crates the row's check
    # names, lifted whole. quote-align is a pure leaf (std +
    # unicode-normalization; align.toml and the golden bank are verbatim data
    # embeds, compared byte-for-byte by the crate's own golden test —
    # provenance lives here only). oicp-types is the evidence slice plus the
    # closure the slice's own fields name: verify's `RequestPriority` brings
    # `knowledge` (the module rides whole, its search/mesh-gossip types and
    # tests with it), and evidence's `Document.record`/`Span.locator` bring
    # `record` and `locator` (self-contained leaves). The upstream crate's
    # other ~35 modules are not in the slice; their deps (futures, toml,
    # kernel-types, tracing) are therefore not in the campaign manifest, and
    # the two `#[cfg(doc)]` manifest imports are cut (named in evidence.rs and
    # knowledge.rs). Upstream lib.rs is a ~40-module record; the campaign
    # lib.rs is the seam record for the five lifted modules and carries the
    # lifted modules' crate-root re-export lines verbatim.
    ("shared/crates/quote-align/Cargo.toml", "crates/quote-align/Cargo.toml"),
    ("shared/crates/quote-align/src/lib.rs", "crates/quote-align/src/lib.rs"),
    ("shared/crates/quote-align/src/align.rs", "crates/quote-align/src/align.rs"),
    ("shared/crates/quote-align/src/align_tests.rs", "crates/quote-align/src/align_tests.rs"),
    ("shared/crates/quote-align/src/config.rs", "crates/quote-align/src/config.rs"),
    ("shared/crates/quote-align/src/golden_tests.rs", "crates/quote-align/src/golden_tests.rs"),
    ("shared/crates/quote-align/src/holds.rs", "crates/quote-align/src/holds.rs"),
    ("shared/crates/quote-align/src/keep.rs", "crates/quote-align/src/keep.rs"),
    ("shared/crates/quote-align/src/norm.rs", "crates/quote-align/src/norm.rs"),
    ("shared/crates/quote-align/src/norm_tests.rs", "crates/quote-align/src/norm_tests.rs"),
    ("shared/crates/quote-align/src/tokens.rs", "crates/quote-align/src/tokens.rs"),
    # quote-align data embeds, verbatim (include_str!; see above).
    ("shared/crates/quote-align/align.toml", "crates/quote-align/align.toml"),
    ("shared/crates/quote-align/bank/bank.txt", "crates/quote-align/bank/bank.txt"),
    ("shared/crates/quote-align/bank/golden.txt", "crates/quote-align/bank/golden.txt"),
    ("shared/crates/oicp-types/Cargo.toml", "crates/oicp-types/Cargo.toml"),
    ("shared/crates/oicp-types/src/lib.rs", "crates/oicp-types/src/lib.rs"),
    ("shared/crates/oicp-types/src/evidence.rs", "crates/oicp-types/src/evidence.rs"),
    ("shared/crates/oicp-types/src/evidence_tests.rs", "crates/oicp-types/src/evidence_tests.rs"),
    ("shared/crates/oicp-types/src/verify.rs", "crates/oicp-types/src/verify.rs"),
    ("shared/crates/oicp-types/src/knowledge.rs", "crates/oicp-types/src/knowledge.rs"),
    ("shared/crates/oicp-types/src/knowledge_tests.rs", "crates/oicp-types/src/knowledge_tests.rs"),
    ("shared/crates/oicp-types/src/locator.rs", "crates/oicp-types/src/locator.rs"),
    ("shared/crates/oicp-types/src/record.rs", "crates/oicp-types/src/record.rs"),
    # lift-evidence: the svrn-side evidence files of LIVE_INVENTORY's Evidence
    # row — sovereign-core's quote_verification.rs, runtime/evidence.rs,
    # runtime/quote_surface.rs, runtime/grounding/*; sovereign-daemon's
    # routes_oicp_verify.rs, routes_oicp_align.rs, oicp_evidence.rs;
    # sovereign-cli's verify_cmd.rs — do NOT land here: they import
    # sovereign-core's types/role and the daemon's state/routes_internal, so
    # their unit is sovereign-core, whose row is lift-dr ("the gate/
    # quote-align to the Evidence"). The `ask`/witness path is LIVE_INVENTORY
    # decision 5, named with the line. Their absence here is the record.

    # cec-s1-1-dr-loop (the wire slice of the DR row, PORT_INVENTORY
    # "sovereign-contracts/src/daemon_wire/research.rs → dr-wire, adapt"):
    # the research family verbatim, plus its module record — upstream
    # daemon_wire.rs is a ~21-family record, the campaign lib.rs carries the
    # research family only (the cut named in the file). The HTTP surface
    # (sovereign-daemon/src/research_http.rs) and the CLI verb
    # (sovereign-cli/src/deep_research_cmd.rs) do NOT land: the only local
    # trees of the source repo are newer than 4b029d3d0 and their bytes
    # differ from the inventory's (651/751 lines vs the table's 478/558), so
    # a lift would not be the source commit's file. The loop's own 18 files
    # are byte-identical between the as-found copy and those trees (checked
    # 2026-10-21); their landing waited on the audit gate's judge (decided
    # at 59fc060) and their pairs are the loop sections below. (The surfaces
    # are now known liftable at 4b029d3d0 — 59fc060 — and wait on the live
    # port; see the loop section.)
    ("shared/crates/sovereign-contracts/src/daemon_wire.rs", "crates/dr-wire/src/lib.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/research.rs", "crates/dr-wire/src/research.rs"),

    # cec-s1-1-dr-loop, the loop's first slice (the leaves; decided at
    # 59fc060: the reached slices land in dr-core as modules). The loop's
    # module graph is one strongly connected unit through deep_research/
    # mod.rs (each submodule reaches `super::super` or `crate::deep_research`),
    # so the controller lands whole with its closure; this slice lands the
    # leaves that reach nothing of it: the run state machine, the RunLock it
    # holds, the kernel's custody/verdict, and the number-word reader. The
    # two crate roots (host-kit, kernel-types) land as module records; the
    # deep_research mod.rs pair is an interim record the verbatim file
    # replaces.
    ("svrn/crates/sovereign-core/src/lib.rs", "crates/dr-core/src/lib.rs"),
    ("svrn/crates/sovereign-core/src/runtime.rs", "crates/dr-core/src/runtime.rs"),
    ("svrn/crates/sovereign-core/src/runtime/number_words.rs", "crates/dr-core/src/runtime/number_words.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/mod.rs", "crates/dr-core/src/deep_research/mod.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/state.rs", "crates/dr-core/src/deep_research/state.rs"),
    ("shared/crates/host-kit/src/lib.rs", "crates/dr-core/src/host_kit.rs"),
    ("shared/crates/kernel-types/src/lib.rs", "crates/dr-core/src/kernel_types.rs"),
    ("shared/crates/kernel-types/src/custody.rs", "crates/dr-core/src/kernel_types/custody.rs"),
    ("shared/crates/kernel-types/src/judgement.rs", "crates/dr-core/src/kernel_types/judgement.rs"),

    # cec-s1-1-dr-loop, the contract slice (PORT_INVENTORY's landing order).
    # Whole: oicp completion/stream/capability/requirements/error/version/
    # response/forced_choice (seam: the `crate::` -> `crate::oicp::` prefix;
    # the two doc-only `#[cfg(doc)]` imports cut), the contract `error`,
    # `slot_policy`, `types/{custody,search_privacy}.rs` (custody: one
    # `use crate::kernel_types;` seam line), `time.rs` (one
    # `use crate::sovereign_time;` seam line) and the sovereign-time leaf.
    # Carved records, the cut named in each file: the oicp crate root,
    # `manifest.rs` (the `features` block), `types/mod.rs`, `traits.rs`
    # (`InferenceProvider`), `egress.rs` (the two reqwest factories cut).
    ("shared/crates/oicp-types/src/lib.rs", "crates/dr-core/src/oicp.rs"),
    ("shared/crates/oicp-types/src/capability.rs", "crates/dr-core/src/oicp/capability.rs"),
    ("shared/crates/oicp-types/src/completion.rs", "crates/dr-core/src/oicp/completion.rs"),
    ("shared/crates/oicp-types/src/completion_stream.rs", "crates/dr-core/src/oicp/completion_stream.rs"),
    ("shared/crates/oicp-types/src/error.rs", "crates/dr-core/src/oicp/error.rs"),
    ("shared/crates/oicp-types/src/forced_choice.rs", "crates/dr-core/src/oicp/forced_choice.rs"),
    ("shared/crates/oicp-types/src/manifest.rs", "crates/dr-core/src/oicp/manifest.rs"),
    ("shared/crates/oicp-types/src/requirements.rs", "crates/dr-core/src/oicp/requirements.rs"),
    ("shared/crates/oicp-types/src/response.rs", "crates/dr-core/src/oicp/response.rs"),
    ("shared/crates/oicp-types/src/version.rs", "crates/dr-core/src/oicp/version.rs"),
    ("shared/crates/sovereign-contracts/src/egress.rs", "crates/dr-core/src/egress.rs"),
    ("shared/crates/sovereign-contracts/src/error.rs", "crates/dr-core/src/error.rs"),
    ("shared/crates/sovereign-contracts/src/slot_policy.rs", "crates/dr-core/src/slot_policy.rs"),
    ("shared/crates/sovereign-contracts/src/traits.rs", "crates/dr-core/src/traits.rs"),
    ("shared/crates/sovereign-contracts/src/types/mod.rs", "crates/dr-core/src/types.rs"),
    ("shared/crates/sovereign-contracts/src/types/custody.rs", "crates/dr-core/src/types/custody.rs"),
    ("shared/crates/sovereign-contracts/src/types/search_privacy.rs", "crates/dr-core/src/types/search_privacy.rs"),
    ("svrn/crates/sovereign-core/src/time.rs", "crates/dr-core/src/time.rs"),
    ("shared/crates/sovereign-time/src/lib.rs", "crates/dr-core/src/sovereign_time.rs"),

    # cec-s1-1-dr-loop, the gate's judge (PORT_INVENTORY's landing order and
    # "The gate's judge", decided at 59fc060). Whole: the judge and its three
    # submodules and two test files (judge.rs: one `use crate::oicp as
    # oicp_types;` seam line), call_census, config, value_presence,
    # number_presence, decline, repair, the claim-class classifier and the
    # router-axis maths it scores with. Carved records, the cut named in each
    # file: grounding/mod.rs, search.rs (the trait), tests.rs (GateMock and
    # the slice's own tests), admission.rs (AdmittedTurn cut), prompts.rs
    # (GK_CAVEAT_PREFIX), retrieval_pipeline.rs (EnvFlag), grounding_journal
    # and its tests (the gate-call census vocabulary). Verbatim, no
    # provenance line (include_str! payloads, the .stderr exception): the
    # classifier's exemplar toml and the four judge fixtures under testdata/
    # (their README is the fixtures' own byte-identity record).
    ("svrn/crates/sovereign-core/src/runtime/grounding/mod.rs", "crates/dr-core/src/runtime/grounding/mod.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/judge.rs", "crates/dr-core/src/runtime/grounding/judge.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/judge/batched.rs", "crates/dr-core/src/runtime/grounding/judge/batched.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/judge/prompts.rs", "crates/dr-core/src/runtime/grounding/judge/prompts.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/judge/scan.rs", "crates/dr-core/src/runtime/grounding/judge/scan.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/judge/tests/mod.rs", "crates/dr-core/src/runtime/grounding/judge/tests/mod.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/judge/tests/claim_scan.rs", "crates/dr-core/src/runtime/grounding/judge/tests/claim_scan.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/judge/tests/prefix_family.rs", "crates/dr-core/src/runtime/grounding/judge/tests/prefix_family.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/call_census.rs", "crates/dr-core/src/runtime/grounding/call_census.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/config.rs", "crates/dr-core/src/runtime/grounding/config.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/value_presence.rs", "crates/dr-core/src/runtime/grounding/value_presence.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/number_presence.rs", "crates/dr-core/src/runtime/grounding/number_presence.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/decline.rs", "crates/dr-core/src/runtime/grounding/decline.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/repair.rs", "crates/dr-core/src/runtime/grounding/repair.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/search.rs", "crates/dr-core/src/runtime/grounding/search.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/tests.rs", "crates/dr-core/src/runtime/grounding/tests.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/testdata/README.md", "crates/dr-core/src/runtime/grounding/testdata/README.md"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/testdata/polluted_answer.md", "crates/dr-core/src/runtime/grounding/testdata/polluted_answer.md"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/testdata/polluted_holdings.txt", "crates/dr-core/src/runtime/grounding/testdata/polluted_holdings.txt"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/testdata/polluted_scan_items.txt", "crates/dr-core/src/runtime/grounding/testdata/polluted_scan_items.txt"),
    ("svrn/crates/sovereign-core/src/runtime/admission.rs", "crates/dr-core/src/runtime/admission.rs"),
    ("svrn/crates/sovereign-core/src/runtime/prompts.rs", "crates/dr-core/src/runtime/prompts.rs"),
    ("svrn/crates/sovereign-core/src/runtime/retrieval_pipeline.rs", "crates/dr-core/src/runtime/retrieval_pipeline.rs"),
    ("svrn/crates/sovereign-core/src/claim_class_classifier.rs", "crates/dr-core/src/claim_class_classifier.rs"),
    ("svrn/crates/sovereign-core/data/router/claim_class_examples.toml", "crates/dr-core/data/router/claim_class_examples.toml"),
    ("svrn/crates/sovereign-core/src/router_axis.rs", "crates/dr-core/src/router_axis.rs"),
    ("shared/crates/sovereign-contracts/src/types/grounding_journal.rs", "crates/dr-core/src/types/grounding_journal.rs"),
    ("shared/crates/sovereign-contracts/src/types/grounding_journal_tests.rs", "crates/dr-core/src/types/grounding_journal_tests.rs"),

    # cec-s1-1-dr-loop, the loop: the controller (mod.rs, now the upstream
    # file, replacing the interim record above) and fourteen siblings.
    # Whole: every file but gym.rs, which is carved (the mock's corpus
    # surface over the U's corpus index is cut, named in the file). mod.rs
    # cuts two declarations and one test, named in the file. Not landed,
    # named in mod.rs: launch.rs and port.rs, the live port (SetupConfig,
    # the remote model client, the reqwest factories, pdf-extract, the U's
    # corpus index); they and the HTTP/CLI surfaces that call them go to
    # dr-live/dr-serve/dr-cli with the live row. Verbatim, no provenance
    # line (data read by fetch.rs's tests, like testdata/ above): three
    # fetch goldens (brocku-title.pdf is port.rs's and stays).
    ("svrn/crates/sovereign-core/src/deep_research/acquisition.rs", "crates/dr-core/src/deep_research/acquisition.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/audit.rs", "crates/dr-core/src/deep_research/audit.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/budget.rs", "crates/dr-core/src/deep_research/budget.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/containment.rs", "crates/dr-core/src/deep_research/containment.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/enrich.rs", "crates/dr-core/src/deep_research/enrich.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/estate.rs", "crates/dr-core/src/deep_research/estate.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/fetch.rs", "crates/dr-core/src/deep_research/fetch.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/gym.rs", "crates/dr-core/src/deep_research/gym.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/icd.rs", "crates/dr-core/src/deep_research/icd.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/notes.rs", "crates/dr-core/src/deep_research/notes.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/render.rs", "crates/dr-core/src/deep_research/render.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/research_run_dir.rs", "crates/dr-core/src/deep_research/research_run_dir.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/search.rs", "crates/dr-core/src/deep_research/search.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/synthesize.rs", "crates/dr-core/src/deep_research/synthesize.rs"),
    ("svrn/crates/sovereign-core/tests/golden/drb1-t2-fetch/chrome-frontiersin.txt", "crates/dr-core/tests/golden/drb1-t2-fetch/chrome-frontiersin.txt"),
    ("svrn/crates/sovereign-core/tests/golden/drb1-t2-fetch/empty-semanticscholar.txt", "crates/dr-core/tests/golden/drb1-t2-fetch/empty-semanticscholar.txt"),
    ("svrn/crates/sovereign-core/tests/golden/drb1-t2-fetch/prose-pmc7184763.txt", "crates/dr-core/tests/golden/drb1-t2-fetch/prose-pmc7184763.txt"),
    # lift-engine (the reindex/ports slice) table catch-up, recorded with
    # lift-source the way the snapshot slice's was (found 2026-10-21): the
    # five files landed with their provenance lines but without their rows.
    ("ingest/crates/corpus-engine/src/engine/daemon_port.rs", "crates/corpus-engine/src/engine/daemon_port.rs"),
    ("ingest/crates/corpus-engine/src/engine/reindex.rs", "crates/corpus-engine/src/engine/reindex.rs"),
    ("ingest/crates/corpus-engine/src/engine/reindex_tests.rs", "crates/corpus-engine/src/engine/reindex_tests.rs"),
    ("ingest/crates/corpus-engine/src/engine/tool_ports.rs", "crates/corpus-engine/src/engine/tool_ports.rs"),
    ("ingest/crates/corpus-engine/src/freshness.rs", "crates/corpus-engine/src/freshness.rs"),

    # lift-source: the acquirers and extractors (LIVE_INVENTORY rows
    # Acquisition/Extraction). The acquirers land whole; the one seam is
    # the `{name}` substitution half of http_api::template, which upstream
    # houses in the sovereign-contracts leaf (not a campaign crate) and
    # which returns to its own historical home beside its wrapper — same
    # re-home reasoning as embed_quirks/IngestProgress, named at the
    # module. The extractors land with three cuts, each named in
    # extractors/mod.rs and at the refusing factory arm: `code` (the old
    # code vertical, E1 per LIVE_INVENTORY §5), `tabular_atoms` (its
    # output is the enrichment::atlas atoms — lift-reader), and the
    # described-asset vertical `described_asset`/`docx`/`xlsx` (the
    # dropped asset_store, LIVE_INVENTORY §2 "p4 / drop", plus the same
    # atoms); `email_rfc5322` lands minus its optional attachment dispatch
    # (the same vertical), cut at each site with its test. Their absence
    # below is the record. The row's e2e: chatgpt_real_export and
    # http_api_pagination_e2e (wiremock dev-dep); parquet_ingest_e2e waits
    # for lift-reader and inline_recipe_e2e drives the dropped
    # LocalCorpusPort (decision 6) — both named in tests/main.rs. The
    # engine seams this row restores (ingest_factories' dispatch,
    # ingest_prebuilt, mark_complete_shards, recipe.rs's extractor-const
    # defaults, the custom acquirer/extractor maps, expected_embed_quirks)
    # ride the pairs their files already carry above.
    ("ingest/crates/corpus-engine/src/acquirers/mod.rs", "crates/corpus-engine/src/acquirers/mod.rs"),
    ("ingest/crates/corpus-engine/src/acquirers/bulk_download.rs", "crates/corpus-engine/src/acquirers/bulk_download.rs"),
    ("ingest/crates/corpus-engine/src/acquirers/huggingface.rs", "crates/corpus-engine/src/acquirers/huggingface.rs"),
    ("ingest/crates/corpus-engine/src/acquirers/inline.rs", "crates/corpus-engine/src/acquirers/inline.rs"),
    ("ingest/crates/corpus-engine/src/acquirers/local_file.rs", "crates/corpus-engine/src/acquirers/local_file.rs"),
    ("ingest/crates/corpus-engine/src/acquirers/http_api/mod.rs", "crates/corpus-engine/src/acquirers/http_api/mod.rs"),
    ("ingest/crates/corpus-engine/src/acquirers/http_api/follow.rs", "crates/corpus-engine/src/acquirers/http_api/follow.rs"),
    ("ingest/crates/corpus-engine/src/acquirers/http_api/pagination.rs", "crates/corpus-engine/src/acquirers/http_api/pagination.rs"),
    ("ingest/crates/corpus-engine/src/acquirers/http_api/rate_limit.rs", "crates/corpus-engine/src/acquirers/http_api/rate_limit.rs"),
    ("ingest/crates/corpus-engine/src/acquirers/http_api/template.rs", "crates/corpus-engine/src/acquirers/http_api/template.rs"),
    ("shared/crates/sovereign-contracts/src/recipe/url_template.rs", "crates/corpus-engine/src/acquirers/http_api/url_template.rs"),
    ("ingest/crates/corpus-engine/src/extractors/alignment_workspace.rs", "crates/corpus-engine/src/extractors/alignment_workspace.rs"),
    ("ingest/crates/corpus-engine/src/extractors/anthropic_export.rs", "crates/corpus-engine/src/extractors/anthropic_export.rs"),
    ("ingest/crates/corpus-engine/src/extractors/chatgpt_export.rs", "crates/corpus-engine/src/extractors/chatgpt_export.rs"),
    ("ingest/crates/corpus-engine/src/extractors/csv.rs", "crates/corpus-engine/src/extractors/csv.rs"),
    ("ingest/crates/corpus-engine/src/extractors/custom_file.rs", "crates/corpus-engine/src/extractors/custom_file.rs"),
    ("ingest/crates/corpus-engine/src/extractors/email_base_subject.rs", "crates/corpus-engine/src/extractors/email_base_subject.rs"),
    ("ingest/crates/corpus-engine/src/extractors/email_embedded.rs", "crates/corpus-engine/src/extractors/email_embedded.rs"),
    ("ingest/crates/corpus-engine/src/extractors/email_embedded_tests.rs", "crates/corpus-engine/src/extractors/email_embedded_tests.rs"),
    ("ingest/crates/corpus-engine/src/extractors/email_rfc5322.rs", "crates/corpus-engine/src/extractors/email_rfc5322.rs"),
    ("ingest/crates/corpus-engine/src/extractors/email_segments.rs", "crates/corpus-engine/src/extractors/email_segments.rs"),
    ("ingest/crates/corpus-engine/src/extractors/email_segments_tests.rs", "crates/corpus-engine/src/extractors/email_segments_tests.rs"),
    ("ingest/crates/corpus-engine/src/extractors/gutenberg_catalog.rs", "crates/corpus-engine/src/extractors/gutenberg_catalog.rs"),
    ("ingest/crates/corpus-engine/src/extractors/html.rs", "crates/corpus-engine/src/extractors/html.rs"),
    ("ingest/crates/corpus-engine/src/extractors/html_sections.rs", "crates/corpus-engine/src/extractors/html_sections.rs"),
    ("ingest/crates/corpus-engine/src/extractors/json.rs", "crates/corpus-engine/src/extractors/json.rs"),
    ("ingest/crates/corpus-engine/src/extractors/json_api.rs", "crates/corpus-engine/src/extractors/json_api.rs"),
    ("ingest/crates/corpus-engine/src/extractors/markdown.rs", "crates/corpus-engine/src/extractors/markdown.rs"),
    ("ingest/crates/corpus-engine/src/extractors/markdown_types.rs", "crates/corpus-engine/src/extractors/markdown_types.rs"),
    ("ingest/crates/corpus-engine/src/extractors/parquet.rs", "crates/corpus-engine/src/extractors/parquet.rs"),
    ("ingest/crates/corpus-engine/src/extractors/plaintext.rs", "crates/corpus-engine/src/extractors/plaintext.rs"),
    ("ingest/crates/corpus-engine/src/extractors/wikipedia_api_article.rs", "crates/corpus-engine/src/extractors/wikipedia_api_article.rs"),
    ("ingest/crates/corpus-engine/src/extractors/wikipedia_catalog.rs", "crates/corpus-engine/src/extractors/wikipedia_catalog.rs"),
    ("ingest/crates/corpus-engine/src/extractors/wikipedia_jsonl.rs", "crates/corpus-engine/src/extractors/wikipedia_jsonl.rs"),
    ("ingest/crates/corpus-engine/src/extractors/wikipedia_structured.rs", "crates/corpus-engine/src/extractors/wikipedia_structured.rs"),
    ("ingest/crates/corpus-engine/src/extractors/wikipedia_types.rs", "crates/corpus-engine/src/extractors/wikipedia_types.rs"),
    ("ingest/crates/corpus-engine/src/extractors/xml.rs", "crates/corpus-engine/src/extractors/xml.rs"),
    ("ingest/crates/corpus-engine/src/extractors/xml_sections.rs", "crates/corpus-engine/src/extractors/xml_sections.rs"),
    # The code extraction route, lifted 2026-11-07 ahead of E1 (operator;
    # docs/OPEN_LAYERS.md §10.1), behind the `code` feature, C and C++ added.
    # The SCIP half of E1 stays out.
    ("ingest/crates/corpus-engine/src/extractors/code/mod.rs", "crates/corpus-engine/src/extractors/code/mod.rs"),
    ("ingest/crates/corpus-engine/queries/go/symbols.scm", "crates/corpus-engine/queries/go/symbols.scm"),
    ("ingest/crates/corpus-engine/queries/javascript/symbols.scm", "crates/corpus-engine/queries/javascript/symbols.scm"),
    ("ingest/crates/corpus-engine/queries/python/symbols.scm", "crates/corpus-engine/queries/python/symbols.scm"),
    ("ingest/crates/corpus-engine/queries/rust/symbols.scm", "crates/corpus-engine/queries/rust/symbols.scm"),
    ("ingest/crates/corpus-engine/queries/typescript/symbols.scm", "crates/corpus-engine/queries/typescript/symbols.scm"),
    ("ingest/crates/corpus-engine/tests/main/chatgpt_real_export.rs", "crates/corpus-engine/tests/main/chatgpt_real_export.rs"),
    ("ingest/crates/corpus-engine/tests/main/http_api_pagination_e2e.rs", "crates/corpus-engine/tests/main/http_api_pagination_e2e.rs"),
    # port-tests-restore-engine: the integration tests that run on lifted code,
    # their fixtures (data: no provenance line), and the atlas_traversal
    # re-export shim two of them reach. The oicp-conformance fixtures land
    # beside the crate's own (upstream reads them from cmnwlth/ by a climb).
    ("ingest/crates/corpus-engine/tests/fixtures/article_kyiv.json", "crates/corpus-engine/tests/fixtures/article_kyiv.json"),
    ("cmnwlth/crates/oicp-conformance/fixture/headings.json", "crates/corpus-engine/tests/fixtures/oicp-conformance/headings.json"),
    ("cmnwlth/crates/oicp-conformance/fixture/transcripts.json", "crates/corpus-engine/tests/fixtures/oicp-conformance/transcripts.json"),
    ("ingest/crates/corpus-engine/tests/fixtures/ontology_snapshots/engineering_atlas.phase1.json", "crates/corpus-engine/tests/fixtures/ontology_snapshots/engineering_atlas.phase1.json"),
    ("ingest/crates/corpus-engine/tests/fixtures/ontology_snapshots/literary_atlas.phase1.json", "crates/corpus-engine/tests/fixtures/ontology_snapshots/literary_atlas.phase1.json"),
    ("ingest/crates/corpus-engine/tests/fixtures/ontology_snapshots/maple_house.phase1.json", "crates/corpus-engine/tests/fixtures/ontology_snapshots/maple_house.phase1.json"),
    ("ingest/crates/corpus-engine/tests/fixtures/ontology_snapshots/maple_house.phase1_terse.json", "crates/corpus-engine/tests/fixtures/ontology_snapshots/maple_house.phase1_terse.json"),
    ("ingest/crates/corpus-engine/tests/fixtures/ontology_snapshots/maple_house.phase6_classifier.json", "crates/corpus-engine/tests/fixtures/ontology_snapshots/maple_house.phase6_classifier.json"),
    ("ingest/crates/corpus-engine/tests/fixtures/ontology_snapshots/philosophy_atlas.phase1.json", "crates/corpus-engine/tests/fixtures/ontology_snapshots/philosophy_atlas.phase1.json"),
    ("ingest/crates/corpus-engine/tests/fixtures/ontology_snapshots/referential_atlas.phase1.json", "crates/corpus-engine/tests/fixtures/ontology_snapshots/referential_atlas.phase1.json"),
    ("ingest/crates/corpus-engine/tests/fixtures/portal_2026_05_08.json", "crates/corpus-engine/tests/fixtures/portal_2026_05_08.json"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_domain_gate/disabled_block_bad_domain.toml", "crates/corpus-engine/tests/fixtures/recipe_domain_gate/disabled_block_bad_domain.toml"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_domain_gate/fixed_atlas_literary.toml", "crates/corpus-engine/tests/fixtures/recipe_domain_gate/fixed_atlas_literary.toml"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_domain_gate/good_field_model_no_domain.toml", "crates/corpus-engine/tests/fixtures/recipe_domain_gate/good_field_model_no_domain.toml"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_domain_gate/good_field_model_registered_domain.toml", "crates/corpus-engine/tests/fixtures/recipe_domain_gate/good_field_model_registered_domain.toml"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_domain_gate/observed_failure_brothers_karamazov.toml", "crates/corpus-engine/tests/fixtures/recipe_domain_gate/observed_failure_brothers_karamazov.toml"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_domain_gate/observed_failure_brothers_karamazov_book_1.toml", "crates/corpus-engine/tests/fixtures/recipe_domain_gate/observed_failure_brothers_karamazov_book_1.toml"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_templates/contracts.facets.txt", "crates/corpus-engine/tests/fixtures/recipe_templates/contracts.facets.txt"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_templates/due-diligence.facets.txt", "crates/corpus-engine/tests/fixtures/recipe_templates/due-diligence.facets.txt"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_templates/engineering-org.facets.txt", "crates/corpus-engine/tests/fixtures/recipe_templates/engineering-org.facets.txt"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_templates/governance.facets.txt", "crates/corpus-engine/tests/fixtures/recipe_templates/governance.facets.txt"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_templates/literary.facets.txt", "crates/corpus-engine/tests/fixtures/recipe_templates/literary.facets.txt"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_templates/materials-lab.facets.txt", "crates/corpus-engine/tests/fixtures/recipe_templates/materials-lab.facets.txt"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_templates/numismatics.facets.txt", "crates/corpus-engine/tests/fixtures/recipe_templates/numismatics.facets.txt"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_templates/patient-community.facets.txt", "crates/corpus-engine/tests/fixtures/recipe_templates/patient-community.facets.txt"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_templates/product-support.facets.txt", "crates/corpus-engine/tests/fixtures/recipe_templates/product-support.facets.txt"),
    ("ingest/crates/corpus-engine/tests/fixtures/recipe_templates/research-notebook.facets.txt", "crates/corpus-engine/tests/fixtures/recipe_templates/research-notebook.facets.txt"),
    ("ingest/crates/corpus-engine/tests/main/atlas_code_structure.rs", "crates/corpus-engine/tests/main/atlas_code_structure.rs"),
    ("ingest/crates/corpus-engine/tests/main/atlas_narrative_markdown.rs", "crates/corpus-engine/tests/main/atlas_narrative_markdown.rs"),
    ("ingest/crates/corpus-engine/tests/main/atoms_schema_back_compat.rs", "crates/corpus-engine/tests/main/atoms_schema_back_compat.rs"),
    ("ingest/crates/corpus-engine/tests/main/custom_ontology_pipeline_e2e.rs", "crates/corpus-engine/tests/main/custom_ontology_pipeline_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/document_outcomes_e2e.rs", "crates/corpus-engine/tests/main/document_outcomes_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/enrichment_type_deciders_census.rs", "crates/corpus-engine/tests/main/enrichment_type_deciders_census.rs"),
    ("ingest/crates/corpus-engine/tests/main/filter_pipeline.rs", "crates/corpus-engine/tests/main/filter_pipeline.rs"),
    ("ingest/crates/corpus-engine/tests/main/heading_paths_e2e.rs", "crates/corpus-engine/tests/main/heading_paths_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/investigation_pipeline_e2e.rs", "crates/corpus-engine/tests/main/investigation_pipeline_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/on_demand_guard.rs", "crates/corpus-engine/tests/main/on_demand_guard.rs"),
    ("ingest/crates/corpus-engine/tests/main/ontology_document_stamps_e2e.rs", "crates/corpus-engine/tests/main/ontology_document_stamps_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/ontology_identity_e2e.rs", "crates/corpus-engine/tests/main/ontology_identity_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/ontology_prompt_snapshots.rs", "crates/corpus-engine/tests/main/ontology_prompt_snapshots.rs"),
    ("ingest/crates/corpus-engine/tests/main/ontology_recipe.rs", "crates/corpus-engine/tests/main/ontology_recipe.rs"),
    ("ingest/crates/corpus-engine/tests/main/ontology_recipe_validate.rs", "crates/corpus-engine/tests/main/ontology_recipe_validate.rs"),
    ("ingest/crates/corpus-engine/tests/main/ontology_resolution_e2e.rs", "crates/corpus-engine/tests/main/ontology_resolution_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/ontology_retrieval_e2e.rs", "crates/corpus-engine/tests/main/ontology_retrieval_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/ontology_source_fields_e2e.rs", "crates/corpus-engine/tests/main/ontology_source_fields_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/pipeline_ontology.rs", "crates/corpus-engine/tests/main/pipeline_ontology.rs"),
    ("ingest/crates/corpus-engine/tests/main/recipe_domain_gate.rs", "crates/corpus-engine/tests/main/recipe_domain_gate.rs"),
    ("ingest/crates/corpus-engine/tests/main/recipe_schema.rs", "crates/corpus-engine/tests/main/recipe_schema.rs"),
    ("ingest/crates/corpus-engine/tests/main/reindex_stamps_freshness.rs", "crates/corpus-engine/tests/main/reindex_stamps_freshness.rs"),
    ("ingest/crates/corpus-engine/tests/main/transcript_documents_e2e.rs", "crates/corpus-engine/tests/main/transcript_documents_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/watcher_e2e.rs", "crates/corpus-engine/tests/main/watcher_e2e.rs"),
    # port-tests-restore-engine: the integration modules that wait on the
    # CorpusEngine methods and the enrichment phase restored with them.
    ("ingest/crates/corpus-engine/tests/main/corpus_read_port_parity.rs", "crates/corpus-engine/tests/main/corpus_read_port_parity.rs"),
    ("ingest/crates/corpus-engine/tests/main/enrichment_requested_flag.rs", "crates/corpus-engine/tests/main/enrichment_requested_flag.rs"),
    ("ingest/crates/corpus-engine/tests/main/index_cache_residency.rs", "crates/corpus-engine/tests/main/index_cache_residency.rs"),
    ("ingest/crates/corpus-engine/tests/main/ingest_failure_modes.rs", "crates/corpus-engine/tests/main/ingest_failure_modes.rs"),
    ("ingest/crates/corpus-engine/tests/main/parquet_ingest_e2e.rs", "crates/corpus-engine/tests/main/parquet_ingest_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/probe_index_residency.rs", "crates/corpus-engine/tests/main/probe_index_residency.rs"),
    ("ingest/crates/corpus-engine/tests/main/query_sharing_cache_invalidation.rs", "crates/corpus-engine/tests/main/query_sharing_cache_invalidation.rs"),
    ("ingest/crates/corpus-engine/tests/main/provider_conformance.rs", "crates/corpus-engine/tests/main/provider_conformance.rs"),
    ("ingest/crates/corpus-engine/src/atlas_traversal/mod.rs", "crates/corpus-engine/src/atlas_traversal/mod.rs"),
    # port-tests-restore-engine: Evidence's compile-fail reds (the .rs fixtures
    # carry provenance trailing; the .stderr goldens are verbatim).
    ("ingest/crates/corpus-engine/tests/evidence_reds.rs", "crates/corpus-engine/tests/evidence_reds.rs"),
    ("ingest/crates/corpus-engine/tests/ui/evidence_by_struct_literal.rs", "crates/corpus-engine/tests/ui/evidence_by_struct_literal.rs"),
    ("ingest/crates/corpus-engine/tests/ui/evidence_by_struct_literal.stderr", "crates/corpus-engine/tests/ui/evidence_by_struct_literal.stderr"),
    ("ingest/crates/corpus-engine/tests/ui/evidence_has_no_public_constructor.rs", "crates/corpus-engine/tests/ui/evidence_has_no_public_constructor.rs"),
    ("ingest/crates/corpus-engine/tests/ui/evidence_has_no_public_constructor.stderr", "crates/corpus-engine/tests/ui/evidence_has_no_public_constructor.stderr"),
    ("ingest/crates/corpus-engine/tests/ui/evidence_is_not_mutable.rs", "crates/corpus-engine/tests/ui/evidence_is_not_mutable.rs"),
    ("ingest/crates/corpus-engine/tests/ui/evidence_is_not_mutable.stderr", "crates/corpus-engine/tests/ui/evidence_is_not_mutable.stderr"),
    ("ingest/crates/corpus-engine/tests/ui/evidence_without_a_custody.rs", "crates/corpus-engine/tests/ui/evidence_without_a_custody.rs"),
    ("ingest/crates/corpus-engine/tests/ui/evidence_without_a_custody.stderr", "crates/corpus-engine/tests/ui/evidence_without_a_custody.stderr"),
    ("ingest/crates/corpus-engine/tests/ui/evidence_without_an_origin.rs", "crates/corpus-engine/tests/ui/evidence_without_an_origin.rs"),
    ("ingest/crates/corpus-engine/tests/ui/evidence_without_an_origin.stderr", "crates/corpus-engine/tests/ui/evidence_without_an_origin.stderr"),
    ("ingest/crates/corpus-engine/tests/ui/harness_positive_control.rs", "crates/corpus-engine/tests/ui/harness_positive_control.rs"),
    ("ingest/crates/corpus-engine/tests/ui/harness_positive_control.stderr", "crates/corpus-engine/tests/ui/harness_positive_control.stderr"),

    # lift-atlas: the typed query (LIVE_INVENTORY "Typed query" row) over the
    # pure enrichment surface it reaches. The atlas_traversal record keeps the
    # typed children + `spans` + `brief` + the test fixture (`brief` rides as
    # closure: the atlas reader's `render_call_chain_brief` reaches
    # `brief::depth_frame_records` — a fn-local use the session's top-of-file
    # grep missed; the compiler caught it, and the closure rule decides it). The
    # `enrichment/` files land whole (the re-export surface over
    # understanding-vocab + `fold` + `clock` + `type_index`). Upstream lib.rs
    # re-exported four engine-leaf shims (`corpus_index::{error,types}`,
    # `::oplog`, `canonical as atlas_canonical`, `articulation`); no kept
    # module reaches them (grep in the row's session log), so the campaign
    # record carries only the `taxonomy` shim the kept files name, and the
    # corpus-index/oplog dependencies are not in the manifest. The upstream
    # lib.rs inline shim test adapts to what the record holds. The two
    # seam files, paired like every earlier row's (the manifest is rewired
    # to the campaign workspace; lib.rs/atlas_traversal.rs are the
    # campaign's own module records — both carry the provenance line).
    ("ingest/crates/understanding-atlas/Cargo.toml", "crates/understanding-atlas/Cargo.toml"),
    ("ingest/crates/understanding-atlas/src/lib.rs", "crates/understanding-atlas/src/lib.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal.rs", "crates/understanding-atlas/src/atlas_traversal.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/classifier.rs", "crates/understanding-atlas/src/atlas_traversal/classifier.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/brief.rs", "crates/understanding-atlas/src/atlas_traversal/brief.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/engine.rs", "crates/understanding-atlas/src/atlas_traversal/engine.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/typed.rs", "crates/understanding-atlas/src/atlas_traversal/typed.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/typed_check.rs", "crates/understanding-atlas/src/atlas_traversal/typed_check.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/typed_group.rs", "crates/understanding-atlas/src/atlas_traversal/typed_group.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/typed_match.rs", "crates/understanding-atlas/src/atlas_traversal/typed_match.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/typed_prompt.rs", "crates/understanding-atlas/src/atlas_traversal/typed_prompt.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/spans.rs", "crates/understanding-atlas/src/atlas_traversal/spans.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/test_fixtures.rs", "crates/understanding-atlas/src/atlas_traversal/test_fixtures.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/tests/typed.rs", "crates/understanding-atlas/src/atlas_traversal/tests/typed.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/tests/typed_ledger.rs", "crates/understanding-atlas/src/atlas_traversal/tests/typed_ledger.rs"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/tests/typed_prompt.rs", "crates/understanding-atlas/src/atlas_traversal/tests/typed_prompt.rs"),
    ("ingest/crates/understanding-atlas/src/enrichment.rs", "crates/understanding-atlas/src/enrichment.rs"),
    ("ingest/crates/understanding-atlas/src/enrichment/atlas.rs", "crates/understanding-atlas/src/enrichment/atlas.rs"),
    ("ingest/crates/understanding-atlas/src/enrichment/atlas/fold.rs", "crates/understanding-atlas/src/enrichment/atlas/fold.rs"),
    ("ingest/crates/understanding-atlas/src/enrichment/ontology.rs", "crates/understanding-atlas/src/enrichment/ontology.rs"),
    ("ingest/crates/understanding-atlas/src/enrichment/ontology/clock.rs", "crates/understanding-atlas/src/enrichment/ontology/clock.rs"),
    ("ingest/crates/understanding-atlas/src/enrichment/ontology/type_index.rs", "crates/understanding-atlas/src/enrichment/ontology/type_index.rs"),
    # understanding-atlas data embeds, verbatim (include_str!/parsed asserts,
    # compared byte-for-byte by the typed_prompt tests — provenance lives
    # here only, like the .stderr goldens and the quote-align bank).
    ("ingest/crates/understanding-atlas/src/atlas_traversal/typed_query_grammar.md", "crates/understanding-atlas/src/atlas_traversal/typed_query_grammar.md"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/tests/data/ans_policies.json", "crates/understanding-atlas/src/atlas_traversal/tests/data/ans_policies.json"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/tests/data/ans_query_documentation.txt", "crates/understanding-atlas/src/atlas_traversal/tests/data/ans_query_documentation.txt"),
    ("ingest/crates/understanding-atlas/src/atlas_traversal/tests/data/ans_query_schema.json", "crates/understanding-atlas/src/atlas_traversal/tests/data/ans_query_schema.json"),

    # lift-atlas: the atlas read/store (LIVE_INVENTORY "Record read" row,
    # decision 2) plus the closure the slice's own fields name — the same
    # closure-rides rule as the evidence row's knowledge/record: `context`
    # (the graph/views the opener, provider and resolver reach), `inventory`
    # (the store's census field), `summary` (the port's summary row),
    # `raptor_read` (the port's summary-row type), `chapter_manifest` (the
    # section join `context::read_section_rows` reads), `wikipedia_columnar`/
    # `wikipedia_graph`/`wiki_store` (the opener's store family). Cut with
    # the row, each named at its site or in the lib record: the analysis
    # modules — `ground/` (the grounding walk), `context/typed.rs` (the
    # typed-query entry), `views::atlas_navigate_ann` (the walk's one
    # reachable door here), `context_filter`, `context_loader`,
    # `cross_corpus`, `governance*`, `investigation_graph`,
    # `parcel_analytics`, `sec_facts`, the reader's own `meta_atlas` — and
    # the checked-in `fixtures`/`testdata` store fixtures (no campaign
    # consumer; `ports::double` keeps its `test-doubles` gate). Upstream's
    # `pub use understanding_atlas::oplog` shim rode the governance modules
    # only. Two re-homes, each named at the site: `question_kind`'s
    # embed-quirks reach repoints to `oicp-types` (lift-engine), and
    # `ports`' `StarterQuestion` re-homes out of sovereign-contracts to the
    # consumer crate (the line's wire crate is the re-home row, L2). The two
    # seam files, paired like every earlier row's (the manifest is rewired
    # to the campaign workspace; lib.rs is the campaign's own module record
    # — both carry the provenance line, not upstream's body).
    ("shared/crates/corpus-engine-atlas-reader/Cargo.toml", "crates/corpus-engine-atlas-reader/Cargo.toml"),
    ("shared/crates/corpus-engine-atlas-reader/src/lib.rs", "crates/corpus-engine-atlas-reader/src/lib.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/ann_store.rs", "crates/corpus-engine-atlas-reader/src/ann_store.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/chapter_manifest.rs", "crates/corpus-engine-atlas-reader/src/chapter_manifest.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/citation.rs", "crates/corpus-engine-atlas-reader/src/citation.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/context.rs", "crates/corpus-engine-atlas-reader/src/context.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/context/graph.rs", "crates/corpus-engine-atlas-reader/src/context/graph.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/context/views.rs", "crates/corpus-engine-atlas-reader/src/context/views.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/evidence_site.rs", "crates/corpus-engine-atlas-reader/src/evidence_site.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/field_model.rs", "crates/corpus-engine-atlas-reader/src/field_model.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/inventory.rs", "crates/corpus-engine-atlas-reader/src/inventory.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/linalg.rs", "crates/corpus-engine-atlas-reader/src/linalg.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/opener.rs", "crates/corpus-engine-atlas-reader/src/opener.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/ports.rs", "crates/corpus-engine-atlas-reader/src/ports.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/ports/double.rs", "crates/corpus-engine-atlas-reader/src/ports/double.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/projection.rs", "crates/corpus-engine-atlas-reader/src/projection.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/provider.rs", "crates/corpus-engine-atlas-reader/src/provider.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/question_kind.rs", "crates/corpus-engine-atlas-reader/src/question_kind.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/raptor_read.rs", "crates/corpus-engine-atlas-reader/src/raptor_read.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/raw.rs", "crates/corpus-engine-atlas-reader/src/raw.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/records.rs", "crates/corpus-engine-atlas-reader/src/records.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/records_tests.rs", "crates/corpus-engine-atlas-reader/src/records_tests.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/resolve.rs", "crates/corpus-engine-atlas-reader/src/resolve.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/schema_report.rs", "crates/corpus-engine-atlas-reader/src/schema_report.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/section_cache.rs", "crates/corpus-engine-atlas-reader/src/section_cache.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/store.rs", "crates/corpus-engine-atlas-reader/src/store.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/summary.rs", "crates/corpus-engine-atlas-reader/src/summary.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/tests/question_kind.rs", "crates/corpus-engine-atlas-reader/src/tests/question_kind.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/wiki_store.rs", "crates/corpus-engine-atlas-reader/src/wiki_store.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/wikipedia_columnar.rs", "crates/corpus-engine-atlas-reader/src/wikipedia_columnar.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/wikipedia_graph.rs", "crates/corpus-engine-atlas-reader/src/wikipedia_graph.rs"),
    # lift-atlas: the StarterQuestion re-home (see the lift-atlas comment
    # above); `EnrichedCorpusSummary`, the source file's other struct, has
    # no consumer in the slice — its absence is the record.
    ("shared/crates/sovereign-contracts/src/daemon_wire/enrich.rs", "crates/corpus-engine-atlas-reader/src/starter_question.rs"),

    # lift-reader (ralph/next/lift STATE row): LIVE_INVENTORY's four slices —
    # the `document_read` reader, the ontology validation, the pass contract
    # and the typed records / RESOLVE — plus the closure the slice's own
    # imports name, each named at its site:
    # - the pipeline vocabulary the reader reaches into (`pipeline::{types,
    #   atlas,text_helpers,atlas_extensions}`, the runner's checkpoint ledger
    #   + failure-head helper, `parse_policy`, `literary` cut to
    #   `prepare_phase_json`, `ontology_schema` cut to `UNCLASSIFIED_RELATION`,
    #   `runner.rs`/`pipelines.rs` as records) — the v2 pipeline generation
    #   around them is the drop list;
    # - the reconciliation tree whole (the typed records' `resolution_sources`
    #   reaches `multi_origin`; the closure rule decides), which returns the
    #   `oplog` crate edge and the `resolve_defaults` half of
    #   `recipe_ontology::language` (its `supply` reads this row's slices);
    # - `enrichment/atlas` as a record over the landed half: the resolution
    #   family, `precision`, the ANN write-side shim (`ann_store`) and the
    #   `analysis` cut to the validate-read tension vocabulary — the
    #   store/writer + first-pass + analysis families keep their cut records;
    # - the tiered handle vocabulary re-homed into `corpus-index::
    #   ingest_port::tiered` (decision 6 drops the port contract, not the
    #   data) and `oicp-types::tool_calls` (the `extract_json_block` the
    #   reader's `text_helpers` re-exports); the `resolve_read_prompt.md` /
    #   `resolve_records_prompt.md` / `resolve_select_prompt.md` /
    #   `window_prompt.md` embeds are verbatim (include_str!, like the
    #   .stderr goldens — provenance lives here only).
    # Cuts carried in the landed files' own notes: the FieldModelPass/
    # TieredPass built-ins + `bridge_field_model_progress` (pass packs), the
    # runner-driven reader e2e + cache-reuse tests and the three
    # writer-round-trip typed-record tests (they return beside the pack/store
    # rows), and `ann_table_is_fresh` (reaches `seed_population`).
    ("ingest/crates/corpus-engine/src/enrichment/checkpoint.rs", "crates/corpus-engine/src/enrichment/checkpoint.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/state.rs", "crates/corpus-engine/src/enrichment/state.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/tiered.rs", "crates/corpus-engine/src/enrichment/tiered.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pass.rs", "crates/corpus-engine/src/enrichment/pass.rs"),
    ("ingest/crates/corpus-engine/src/engine/pass.rs", "crates/corpus-engine/src/engine/pass.rs"),
    # port-diffs: the field-model pass pack (the FieldModelPass, its domain
    # registry and domains/), lifted whole so the registry knows upstream's
    # four passes and recipe.rs's load-time type/domain guards return
    # verbatim. `provider_inference` stays cut (it reaches sovereign-contracts,
    # an edge corpus-engine does not have); `chunk_ner*`, `code_intel` and
    # `governance` stay cut with their rows.
    ("ingest/crates/corpus-engine/src/enrichment/alignment.rs", "crates/corpus-engine/src/enrichment/alignment.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/clustering.rs", "crates/corpus-engine/src/enrichment/clustering.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/domain_registry.rs", "crates/corpus-engine/src/enrichment/domain_registry.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/entity_extraction.rs", "crates/corpus-engine/src/enrichment/entity_extraction.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/fault_lines.rs", "crates/corpus-engine/src/enrichment/fault_lines.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/field_atoms.rs", "crates/corpus-engine/src/enrichment/field_atoms.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/field_engine.rs", "crates/corpus-engine/src/enrichment/field_engine.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/filter.rs", "crates/corpus-engine/src/enrichment/filter.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/open_questions.rs", "crates/corpus-engine/src/enrichment/open_questions.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/sep.rs", "crates/corpus-engine/src/enrichment/sep.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/skeleton_parse.rs", "crates/corpus-engine/src/enrichment/skeleton_parse.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/domains/business_email.rs", "crates/corpus-engine/src/enrichment/domains/business_email.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/domains/conversational.rs", "crates/corpus-engine/src/enrichment/domains/conversational.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/domains/institutional.rs", "crates/corpus-engine/src/enrichment/domains/institutional.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/domains/mod.rs", "crates/corpus-engine/src/enrichment/domains/mod.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/domains/personal.rs", "crates/corpus-engine/src/enrichment/domains/personal.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/domains/philosophy.rs", "crates/corpus-engine/src/enrichment/domains/philosophy.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/ontology/validate.rs", "crates/corpus-engine/src/enrichment/ontology/validate.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/ontology/validate_derived.rs", "crates/corpus-engine/src/enrichment/ontology/validate_derived.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/ontology/validate_layer.rs", "crates/corpus-engine/src/enrichment/ontology/validate_layer.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/ontology/validate_layer_tests.rs", "crates/corpus-engine/src/enrichment/ontology/validate_layer_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/types.rs", "crates/corpus-engine/src/enrichment/pipeline/types.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/atlas.rs", "crates/corpus-engine/src/enrichment/pipeline/atlas.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/text_helpers.rs", "crates/corpus-engine/src/enrichment/pipeline/text_helpers.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/atlas_extensions.rs", "crates/corpus-engine/src/enrichment/pipeline/atlas_extensions.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/runner/checkpoint.rs", "crates/corpus-engine/src/enrichment/pipeline/runner/checkpoint.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/parse_policy.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/parse_policy.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/runner.rs", "crates/corpus-engine/src/enrichment/pipeline/runner.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/mod.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/literary.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/literary.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/ontology_schema.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/ontology_schema.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/cache_reuse_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/cache_reuse_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/cache.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/cache.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/claim_check_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/claim_check_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/line_classes.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/line_classes.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/line_classes_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/line_classes_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/pick.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/pick.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/pick_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/pick_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/projection.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/projection.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/projection_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/projection_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/schema.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/schema.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/validation.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/validation.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/voices_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/voices_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_answer.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_answer.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_grade_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_grade_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_lifecycle_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_lifecycle_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_names_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_names_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_particulars.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_particulars.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_prompt.md", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_prompt.md"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_ref_targets_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_ref_targets_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_refs.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_refs.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_text.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_text.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_voice.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_voice.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_widen_tests.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/window_widen_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/reconciliation/mod.rs", "crates/corpus-engine/src/enrichment/reconciliation.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/reconciliation/signals.rs", "crates/corpus-engine/src/enrichment/reconciliation/signals.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/reconciliation/identity_signals.rs", "crates/corpus-engine/src/enrichment/reconciliation/identity_signals.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/reconciliation/multi_origin.rs", "crates/corpus-engine/src/enrichment/reconciliation/multi_origin.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/reconciliation/oplog.rs", "crates/corpus-engine/src/enrichment/reconciliation/oplog.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/reconciliation/reified.rs", "crates/corpus-engine/src/enrichment/reconciliation/reified.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/mod.rs", "crates/corpus-engine/src/enrichment/atlas.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/precision.rs", "crates/corpus-engine/src/enrichment/atlas/precision.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/ann_store.rs", "crates/corpus-engine/src/enrichment/atlas/ann_store.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis.rs", "crates/corpus-engine/src/enrichment/atlas/analysis.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution.rs", "crates/corpus-engine/src/enrichment/atlas/resolution.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_documents.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_documents.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_documents_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_documents_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_identity.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_identity.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_ontology.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_ontology.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_placement.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_placement.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_placement_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_placement_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_sources.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_sources.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/membership.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/membership.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/membership_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/membership_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/outcome.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/outcome.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/protocol.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/protocol.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/protocol_moves.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/protocol_moves.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/protocol_moves_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/protocol_moves_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/protocol_support.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/protocol_support.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/read_fields.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/read_fields.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/read_fields_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/read_fields_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/ref_targets_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/ref_targets_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/statement_refs.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/statement_refs.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/statement_refs_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/statement_refs_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_derived/tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_identity/source_subject.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_identity/source_subject.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_identity/source_subject_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_identity/source_subject_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/declared_document_read_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/declared_document_read_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/described.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/described.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/described_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/described_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/evidence.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/evidence.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/evidence_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/evidence_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/link.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/link.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/local_subjects.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/local_subjects.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/mentions.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/mentions.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/mentions_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/mentions_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/named.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/named.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/nearest.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/nearest.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/retire.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/retire.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/statement_atoms.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/statement_atoms.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/statement_atoms_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/statement_atoms_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_records/tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_sources/fields.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_sources/fields.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution_sources/fields_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution_sources/fields_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/answer.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/answer.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/apart.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/apart.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/apart_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/apart_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/by.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/by.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/described.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/described.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/described_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/described_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/drive.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/drive.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/drive_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/drive_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/estimate.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/estimate.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/estimate_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/estimate_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/fields.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/fields.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/necessary_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/necessary_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/open_identity_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/open_identity_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/passage.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/passage.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/propose.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/propose.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/read.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/read.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/seed.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/seed.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/select.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/select.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/settle.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/settle.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/settle_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/settle_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/weigh.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/weigh.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/weigh_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/weigh_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/weighed_tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolve_records/weighed_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution/tests.rs", "crates/corpus-engine/src/enrichment/atlas/resolution/tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution/tests_fixtures.rs", "crates/corpus-engine/src/enrichment/atlas/resolution/tests_fixtures.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution/tests_matching.rs", "crates/corpus-engine/src/enrichment/atlas/resolution/tests_matching.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution/tests_trajectory.rs", "crates/corpus-engine/src/enrichment/atlas/resolution/tests_trajectory.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution/tests_typed_extension.rs", "crates/corpus-engine/src/enrichment/atlas/resolution/tests_typed_extension.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/resolution/trajectories.rs", "crates/corpus-engine/src/enrichment/atlas/resolution/trajectories.rs"),
    ("ingest/crates/corpus-engine/src/recipe_ontology/resolve_defaults_tests.rs", "crates/corpus-engine/src/recipe_ontology/resolve_defaults_tests.rs"),
    ("shared/crates/corpus-index/src/ingest_port/tiered.rs", "crates/corpus-index/src/ingest_port/tiered.rs"),
    ("shared/crates/oicp-types/src/tool_calls.rs", "crates/oicp-types/src/tool_calls.rs"),

    # lift-build (the build-crate closure in corpus-engine, commit series):
    # decision 4's build/resolve drivers reach the v2 atlas pipeline and the
    # atlas store/writer row through `PipelineRegistry::builtin()`,
    # `resolve_pipeline` and the ANN backfill, so the closure lands beside
    # them (the closure-rides rule; the atlas.rs/pipelines.rs records name
    # what returned and what stayed cut). The cuts inside landed files, each
    # named at its site: writer's store-round-trip test module (reaches
    # `atlas::store` — the store landed, the test module returns beside the
    # store row's remaining consumers), writer's `write_atlas_gaps`/
    # `write_atlas_pattern_findings` (the p3 apps' write API), domain.rs's
    # test module (drives the `domains::philosophy` fixture), context.rs's
    # test module (drives `atlas::store` + the write-side provider),
    # strategies/mod.rs's `code_walk` arm (the E1 code vertical), and the
    # `ATTR_DEONTIC` re-home from the leaf's `governance_view` into
    # `parse_policy` beside its landed reader (`governance*` stays cut).
    # progress.rs is the re-home of the sovereign-contracts wire module
    # (the IngestProgress precedent); the pipeline prompts/, ontologies/
    # and *_prompts/ trees are verbatim data embeds — provenance lives
    # here only, like the .stderr goldens.
    ("ingest/crates/corpus-engine/src/enrichment/asker.rs", "crates/corpus-engine/src/enrichment/asker.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/asker_tests.rs", "crates/corpus-engine/src/enrichment/asker_tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/domain.rs", "crates/corpus-engine/src/enrichment/domain.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/prompts.rs", "crates/corpus-engine/src/enrichment/pipeline/prompts.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/chapter_manifest.rs", "crates/corpus-engine/src/enrichment/pipeline/chapter_manifest.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/trait_def.rs", "crates/corpus-engine/src/enrichment/pipeline/trait_def.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/registry.rs", "crates/corpus-engine/src/enrichment/pipeline/registry.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/phase_cache.rs", "crates/corpus-engine/src/enrichment/pipeline/phase_cache.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/exemplar_bank.rs", "crates/corpus-engine/src/enrichment/pipeline/exemplar_bank.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/enrich_progress.rs", "crates/corpus-engine/src/enrichment/pipeline/progress.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/sketch_parse.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/sketch_parse.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/literary_atlas.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/literary_atlas.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/literary.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/literary.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/configurable_atlas.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/configurable_atlas.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/conversation_atlas.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/conversation_atlas.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/declaration.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/declaration.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/engineering_atlas.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/engineering_atlas.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/genre.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/genre.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/ontology_parse.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/ontology_parse.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/ontology_prompt.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/ontology_prompt.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/ontology_prompt/tests.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/ontology_prompt/tests.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/philosophy_atlas.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/philosophy_atlas.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/referential_atlas.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/referential_atlas.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/relation_focus.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/relation_focus.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/parse_policy.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/parse_policy.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/ontology_schema.rs", "crates/corpus-engine/src/enrichment/pipeline/pipelines/ontology_schema.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/mod.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/mod.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/tensions.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/tensions.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/tension_policy.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/tension_policy.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/tension_classifier.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/tension_classifier.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/holistic_classifier.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/holistic_classifier.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/tension_shape.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/tension_shape.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/tension_fields.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/tension_fields.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/configuration.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/configuration.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/writer.rs", "crates/corpus-engine/src/enrichment/atlas/writer.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/store.rs", "crates/corpus-engine/src/enrichment/atlas/store.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/store/configures.rs", "crates/corpus-engine/src/enrichment/atlas/store/configures.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/store/derivation.rs", "crates/corpus-engine/src/enrichment/atlas/store/derivation.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/summary.rs", "crates/corpus-engine/src/enrichment/atlas/summary.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/seed_population.rs", "crates/corpus-engine/src/enrichment/atlas/seed_population.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/context.rs", "crates/corpus-engine/src/enrichment/atlas/context.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/context_loader.rs", "crates/corpus-engine/src/enrichment/atlas/context_loader.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/ingestion.rs", "crates/corpus-engine/src/enrichment/atlas/ingestion.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/registry.rs", "crates/corpus-engine/src/enrichment/atlas/registry.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/provider.rs", "crates/corpus-engine/src/enrichment/atlas/provider.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/cross_corpus.rs", "crates/corpus-engine/src/enrichment/atlas/cross_corpus.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/atoms_delta.rs", "crates/corpus-engine/src/enrichment/atlas/atoms_delta.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/doc_to_atoms.rs", "crates/corpus-engine/src/enrichment/atlas/doc_to_atoms.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/strategies/mod.rs", "crates/corpus-engine/src/enrichment/atlas/strategies/mod.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/strategies/structure_first.rs", "crates/corpus-engine/src/enrichment/atlas/strategies/structure_first.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/strategies/newsworthy_events.rs", "crates/corpus-engine/src/enrichment/atlas/strategies/newsworthy_events.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/context_loader.rs", "crates/corpus-engine-atlas-reader/src/context_loader.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/context_filter.rs", "crates/corpus-engine-atlas-reader/src/context_filter.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/cross_corpus.rs", "crates/corpus-engine-atlas-reader/src/cross_corpus.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/ground/mod.rs", "crates/corpus-engine-atlas-reader/src/ground/mod.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/ground/report.rs", "crates/corpus-engine-atlas-reader/src/ground/report.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/ground/select.rs", "crates/corpus-engine-atlas-reader/src/ground/select.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/ground/summaries.rs", "crates/corpus-engine-atlas-reader/src/ground/summaries.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/ground/tests.rs", "crates/corpus-engine-atlas-reader/src/ground/tests.rs"),
    # lift-build: the enrichment build/resolve/inference. Slices, not crates:
    # sovereign-contracts carries the modules the build's closure names (the
    # cut in each file's header names the rest); oicp-client carries
    # RemoteApiProvider's wire; the catalog moves whole; the build crate drops
    # the p3 analysis phases (tensions/gaps/configuration — the live slice
    # carries the analysis in corpus-engine's atlas::analysis). oicp-types'
    # `tool` module rides this row: the build's DeclaredTool descriptors
    # compile against its ToolDescriptor.
    ("shared/crates/oicp-types/src/tool.rs", "crates/oicp-types/src/tool.rs"),
    ("shared/crates/sovereign-contracts/src/error.rs", "crates/sovereign-contracts/src/error.rs"),
    ("shared/crates/sovereign-contracts/src/egress.rs", "crates/sovereign-contracts/src/egress.rs"),
    ("shared/crates/sovereign-contracts/src/rebrand.rs", "crates/sovereign-contracts/src/rebrand.rs"),
    ("shared/crates/sovereign-contracts/src/setup_config.rs", "crates/sovereign-contracts/src/setup_config.rs"),
    ("shared/crates/sovereign-contracts/src/setup_config_env.rs", "crates/sovereign-contracts/src/setup_config_env.rs"),
    ("shared/crates/sovereign-contracts/src/decode_allowlist.rs", "crates/sovereign-contracts/src/decode_allowlist.rs"),
    ("shared/crates/sovereign-contracts/src/structured_output.rs", "crates/sovereign-contracts/src/structured_output.rs"),
    ("shared/crates/sovereign-contracts/src/engine_config.rs", "crates/sovereign-contracts/src/engine_config.rs"),
    ("shared/crates/sovereign-contracts/src/engine_observe.rs", "crates/sovereign-contracts/src/engine_observe.rs"),
    ("shared/crates/sovereign-contracts/src/engine_state.rs", "crates/sovereign-contracts/src/engine_state.rs"),
    ("shared/crates/sovereign-contracts/src/traits.rs", "crates/sovereign-contracts/src/traits.rs"),
    ("shared/crates/sovereign-contracts/src/types/mod.rs", "crates/sovereign-contracts/src/types/mod.rs"),
    ("shared/crates/sovereign-contracts/src/types/routing.rs", "crates/sovereign-contracts/src/types/routing.rs"),
    ("shared/crates/sovereign-contracts/src/types/custody.rs", "crates/sovereign-contracts/src/types/custody.rs"),
    ("shared/crates/sovereign-contracts/src/types/search_privacy.rs", "crates/sovereign-contracts/src/types/search_privacy.rs"),
    ("shared/crates/sovereign-contracts/src/types/tool_context.rs", "crates/sovereign-contracts/src/types/tool_context.rs"),
    ("shared/crates/sovereign-contracts/src/tool_manifest/mod.rs", "crates/sovereign-contracts/src/tool_manifest/mod.rs"),
    ("shared/crates/sovereign-contracts/tool-manifests/_TEMPLATE.toml", "crates/sovereign-contracts/tool-manifests/_TEMPLATE.toml"),
    ("shared/crates/sovereign-contracts/tool-manifests/code.toml", "crates/sovereign-contracts/tool-manifests/code.toml"),
    ("shared/crates/sovereign-contracts/tool-manifests/knowledge.toml", "crates/sovereign-contracts/tool-manifests/knowledge.toml"),
    ("shared/crates/sovereign-contracts/tool-manifests/enrich.toml", "crates/sovereign-contracts/tool-manifests/enrich.toml"),
    ("shared/crates/sovereign-contracts/tool-manifests/work-atlas.toml", "crates/sovereign-contracts/tool-manifests/work-atlas.toml"),
    ("shared/crates/sovereign-contracts/tool-manifests/solve.toml", "crates/sovereign-contracts/tool-manifests/solve.toml"),
    ("shared/crates/oicp-client/src/lib.rs", "crates/oicp-client/src/lib.rs"),
    ("shared/crates/oicp-client/src/chat_wire.rs", "crates/oicp-client/src/chat_wire.rs"),
    ("shared/crates/oicp-client/src/chat_wire/tests.rs", "crates/oicp-client/src/chat_wire/tests.rs"),
    ("shared/crates/oicp-client/src/shed.rs", "crates/oicp-client/src/shed.rs"),
    ("shared/crates/oicp-client/src/loopback.rs", "crates/oicp-client/src/loopback.rs"),
    ("shared/crates/oicp-client/src/loopback_tests.rs", "crates/oicp-client/src/loopback_tests.rs"),
    ("shared/crates/oicp-client/src/outbound.rs", "crates/oicp-client/src/outbound.rs"),
    ("shared/crates/oicp-client/src/outbound_tests.rs", "crates/oicp-client/src/outbound_tests.rs"),
    ("shared/crates/oicp-client/src/response_wire.rs", "crates/oicp-client/src/response_wire.rs"),
    ("shared/crates/oicp-client/src/response_wire/tests.rs", "crates/oicp-client/src/response_wire/tests.rs"),
    ("ingest/crates/sovereign-enrichment-catalog/Cargo.toml", "crates/sovereign-enrichment-catalog/Cargo.toml"),
    ("ingest/crates/sovereign-enrichment-catalog/src/lib.rs", "crates/sovereign-enrichment-catalog/src/lib.rs"),
    ("ingest/crates/sovereign-enrichment-catalog/src/catalog.rs", "crates/sovereign-enrichment-catalog/src/catalog.rs"),
    ("ingest/crates/sovereign-enrichment-catalog/src/config.rs", "crates/sovereign-enrichment-catalog/src/config.rs"),
    ("ingest/crates/sovereign-enrichment-catalog/src/paths.rs", "crates/sovereign-enrichment-catalog/src/paths.rs"),
    ("ingest/crates/sovereign-enrichment-catalog/src/port.rs", "crates/sovereign-enrichment-catalog/src/port.rs"),
    ("ingest/crates/sovereign-enrichment-catalog/tests/watched_config.rs", "crates/sovereign-enrichment-catalog/tests/watched_config.rs"),
    ("ingest/crates/sovereign-enrichment-build/Cargo.toml", "crates/sovereign-enrichment-build/Cargo.toml"),
    ("ingest/crates/sovereign-enrichment-build/src/lib.rs", "crates/sovereign-enrichment-build/src/lib.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/atlas_phase_cmd.rs", "crates/sovereign-enrichment-build/src/atlas_phase_cmd.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/atlas_resolve.rs", "crates/sovereign-enrichment-build/src/atlas_resolve.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/atlas_resolve_tests.rs", "crates/sovereign-enrichment-build/src/atlas_resolve_tests.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/atlas_resolve_documents.rs", "crates/sovereign-enrichment-build/src/atlas_resolve_documents.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/atlas_resolve_documents_tests.rs", "crates/sovereign-enrichment-build/src/atlas_resolve_documents_tests.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/atlas_resolve_documents_replay_tests.rs", "crates/sovereign-enrichment-build/src/atlas_resolve_documents_replay_tests.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/resolve_statements.rs", "crates/sovereign-enrichment-build/src/resolve_statements.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/extract/args.rs", "crates/sovereign-enrichment-build/src/extract/args.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/extract/mod.rs", "crates/sovereign-enrichment-build/src/extract/mod.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/extract/tests.rs", "crates/sovereign-enrichment-build/src/extract/tests.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/extract/tokens.rs", "crates/sovereign-enrichment-build/src/extract/tokens.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/inference_client/mod.rs", "crates/sovereign-enrichment-build/src/inference_client/mod.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/inference_client/wire.rs", "crates/sovereign-enrichment-build/src/inference_client/wire.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/inference_client/consent.rs", "crates/sovereign-enrichment-build/src/inference_client/consent.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/inference_client/negotiate.rs", "crates/sovereign-enrichment-build/src/inference_client/negotiate.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/build/mod.rs", "crates/sovereign-enrichment-build/src/build/mod.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/build/plan.rs", "crates/sovereign-enrichment-build/src/build/plan.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/build/steps.rs", "crates/sovereign-enrichment-build/src/build/steps.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/build/extract_step.rs", "crates/sovereign-enrichment-build/src/build/extract_step.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/build/read_cache.rs", "crates/sovereign-enrichment-build/src/build/read_cache.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/corpus_io.rs", "crates/sovereign-enrichment-build/src/corpus_io.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/corpus_io_tests.rs", "crates/sovereign-enrichment-build/src/corpus_io_tests.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/pipeline_map.rs", "crates/sovereign-enrichment-build/src/pipeline_map.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/pipeline_resolve.rs", "crates/sovereign-enrichment-build/src/pipeline_resolve.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/source_loader.rs", "crates/sovereign-enrichment-build/src/source_loader.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/window_manifest.rs", "crates/sovereign-enrichment-build/src/window_manifest.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/window_manifest_tests.rs", "crates/sovereign-enrichment-build/src/window_manifest_tests.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/schema_review.rs", "crates/sovereign-enrichment-build/src/schema_review.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/seed_cmd.rs", "crates/sovereign-enrichment-build/src/seed_cmd.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/layer_contract_tests.rs", "crates/sovereign-enrichment-build/src/layer_contract_tests.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/layer_contract_tests/contracts.rs", "crates/sovereign-enrichment-build/src/layer_contract_tests/contracts.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/layer_contract_tests/identity.rs", "crates/sovereign-enrichment-build/src/layer_contract_tests/identity.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/layer_contract_tests/mailraw.rs", "crates/sovereign-enrichment-build/src/layer_contract_tests/mailraw.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/layer_contract_tests/protocol.rs", "crates/sovereign-enrichment-build/src/layer_contract_tests/protocol.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/layer_contract_tests/reader.rs", "crates/sovereign-enrichment-build/src/layer_contract_tests/reader.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/layer_contract_tests/records.rs", "crates/sovereign-enrichment-build/src/layer_contract_tests/records.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/layer_contract_tests/window_oracle.rs", "crates/sovereign-enrichment-build/src/layer_contract_tests/window_oracle.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/mock_provider.rs", "crates/sovereign-enrichment-build/src/mock_provider.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/test_env.rs", "crates/sovereign-enrichment-build/src/test_env.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/integration_tests.rs", "crates/sovereign-enrichment-build/src/integration_tests.rs"),
    # lift-build closure adds (same row): the p3 phase drivers land after all
    # — the build plan's Step enum and its skip-logic tests name them, and
    # cutting the drivers would have meant rewriting upstream tests; the
    # fixtures land as data (no provenance line is possible in TOML/JSON/EML).
    ("ingest/crates/sovereign-enrichment-build/src/atlas_tensions.rs", "crates/sovereign-enrichment-build/src/atlas_tensions.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/atlas_tensions_classify.rs", "crates/sovereign-enrichment-build/src/atlas_tensions_classify.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/atlas_tensions_holistic.rs", "crates/sovereign-enrichment-build/src/atlas_tensions_holistic.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/atlas_gaps.rs", "crates/sovereign-enrichment-build/src/atlas_gaps.rs"),
    ("ingest/crates/sovereign-enrichment-build/src/atlas_configuration.rs", "crates/sovereign-enrichment-build/src/atlas_configuration.rs"),
    # -- the engine-side closure the build's drivers reach (corpus-engine) --
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/runner.rs", "crates/corpus-engine/src/enrichment/pipeline/runner.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/tests/runner.rs", "crates/corpus-engine/src/enrichment/pipeline/tests/runner.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/tests/runner_text.rs", "crates/corpus-engine/src/enrichment/pipeline/tests/runner_text.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/tests/runner_phases.rs", "crates/corpus-engine/src/enrichment/pipeline/tests/runner_phases.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/tests/runner_relation_focus.rs", "crates/corpus-engine/src/enrichment/pipeline/tests/runner_relation_focus.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/run_output.rs", "crates/corpus-engine/src/enrichment/pipeline/run_output.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/vector_clustering.rs", "crates/corpus-engine/src/enrichment/pipeline/vector_clustering.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/atom_normalizer.rs", "crates/corpus-engine/src/enrichment/pipeline/atom_normalizer.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/atlas_clustering.rs", "crates/corpus-engine/src/enrichment/pipeline/atlas_clustering.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/runner_support.rs", "crates/corpus-engine/src/enrichment/pipeline/document_read/runner_support.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/schema_validation.rs", "crates/corpus-engine/src/enrichment/atlas/schema_validation.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/ontology_coverage.rs", "crates/corpus-engine/src/enrichment/atlas/ontology_coverage.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/gaps.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/gaps.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/patterns_adapter.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/patterns_adapter.rs"),
    # port-tests-restore-engine: sec_facts' recipe half, the one thing the
    # engine's CorpusReadPort::declared_authority_tool reads; the store half
    # (the atlas-reader's sec_facts) stays cut, named in the files.
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/sec_facts/mod.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/sec_facts/mod.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/atlas/analysis/sec_facts/discovery.rs", "crates/corpus-engine/src/enrichment/atlas/analysis/sec_facts/discovery.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/investigation/mod.rs", "crates/corpus-engine/src/enrichment/investigation/mod.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/investigation/graph.rs", "crates/corpus-engine/src/enrichment/investigation/graph.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/investigation/extract.rs", "crates/corpus-engine/src/enrichment/investigation/extract.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/investigation/normalize.rs", "crates/corpus-engine/src/enrichment/investigation/normalize.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/investigation/recoalesce.rs", "crates/corpus-engine/src/enrichment/investigation/recoalesce.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/investigation/aggregate.rs", "crates/corpus-engine/src/enrichment/investigation/aggregate.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/investigation/checkpoint.rs", "crates/corpus-engine/src/enrichment/investigation/checkpoint.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/investigation/patterns.rs", "crates/corpus-engine/src/enrichment/investigation/patterns.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/tokens.rs", "crates/corpus-engine/src/enrichment/tokens.rs"),
    ("ingest/crates/corpus-engine/src/sharding.rs", "crates/corpus-engine/src/sharding.rs"),
    ("shared/crates/corpus-engine-atlas-reader/src/investigation_graph.rs", "crates/corpus-engine-atlas-reader/src/investigation_graph.rs"),
    # -- corpus-index closure: the /v1/models probe surface and the
    #    enrichment-config port the catalog implements --
    ("shared/crates/corpus-index/src/v1_models.rs", "crates/corpus-index/src/v1_models.rs"),
    ("shared/crates/corpus-index/src/ingest_port/enrich_config.rs", "crates/corpus-index/src/ingest_port/enrich_config.rs"),
    # -- oicp-types closure: the slot/tool/chat-turn/openai wire vocabulary
    #    the provider surface names --
    ("shared/crates/oicp-types/src/slot.rs", "crates/oicp-types/src/slot.rs"),
    ("shared/crates/oicp-types/src/chat_turn.rs", "crates/oicp-types/src/chat_turn.rs"),
    ("shared/crates/oicp-types/src/openai_types.rs", "crates/oicp-types/src/openai_types.rs"),
    ("shared/crates/oicp-types/src/openai_types_tests.rs", "crates/oicp-types/src/openai_types_tests.rs"),
    # -- sovereign-contracts slice adds reached by the compile --
    ("shared/crates/sovereign-contracts/src/openai_http.rs", "crates/sovereign-contracts/src/openai_http.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire.rs", "crates/sovereign-contracts/src/daemon_wire.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/enrich_catalog.rs", "crates/sovereign-contracts/src/daemon_wire/enrich_catalog.rs"),
    ("shared/crates/sovereign-contracts/src/index_layout.rs", "crates/sovereign-contracts/src/index_layout.rs"),
    ("shared/crates/sovereign-contracts/src/double.rs", "crates/sovereign-contracts/src/double.rs"),
    ("shared/crates/sovereign-contracts/src/types/edit_slot.rs", "crates/sovereign-contracts/src/types/edit_slot.rs"),

    # lift-dr: the DR loop, the HTTP/CLI/wire, and the gate/quote-align to
    # the Evidence (LIVE_INVENTORY, the DR row). The row opened on the
    # as-found commit 74757c6, which landed the loop mid-flight with its
    # contract slices as in-crate copies of sovereign-contracts (that leaf
    # was not yet a campaign crate); this row finished the closure by
    # growing the landed `sovereign-contracts` to the union slice and
    # re-pointing sovereign-core at it — upstream sovereign-core re-exports
    # every contract module at the same `sovereign_core::` paths (its
    # lib.rs lines 62-69), so the loop's imports stand and each contract
    # type has ONE definition in the workspace. The consolidated pair table
    # below is the final state; scripts/lift_dr_files.py (the as-found
    # session's copy script) is superseded by it. Named cuts live beside
    # themselves in the landed files; the row's named-cut list is in
    # sovereign-core's lib.rs and Cargo.toml records.
    #
    # -- the DR loop itself (sovereign-core's own modules) --
    # cec-dedup-dr (L6): the loop's one home is dr-core. The pairs of the
    # fifteen loop modules, mod.rs, the gate's judge slice (grounding's
    # record, judge/, call_census, config, value/number presence, decline,
    # repair, search, tests, testdata/), number_words, admission, time,
    # router_axis, the claim-class classifier and its exemplars, the three
    # fetch goldens and the contract crate's research wire left this table:
    # their files were deleted here, and their one pair is cec-s1-1-dr-loop's
    # into dr-core/dr-wire (above). `replay` and `specifics` moved with the
    # judge they reach (their pairs below take dr-core's path). What stays in
    # sovereign-core is the live port (launch, port) and the surfaces,
    # cec-d1-live's to move; deep_research/mod.rs and runtime/grounding.rs
    # are seam records with no upstream file.
    ("svrn/crates/sovereign-core/src/deep_research/launch.rs", "crates/sovereign-core/src/deep_research/launch.rs"),
    ("svrn/crates/sovereign-core/src/deep_research/port.rs", "crates/sovereign-core/src/deep_research/port.rs"),
    # -- the DR's HTTP/CLI/wire (daemon/cli re-homes, seams named in the files) --
    ("svrn/crates/sovereign-daemon/src/research_http.rs", "crates/sovereign-core/src/research_http.rs"),
    ("svrn/crates/sovereign-daemon/src/http_response.rs", "crates/sovereign-core/src/http_response.rs"),
    ("svrn/crates/sovereign-cli/src/deep_research_cmd.rs", "crates/sovereign-core/src/deep_research_cmd.rs"),
    # -- port-host: ceek-serve, the host the lifted routes serve from; its
    # state/auth/lib/main are campaign code (no upstream file) --
    ("svrn/crates/sovereign-daemon/src/double/mod.rs", "crates/ceek-serve/src/double/mod.rs"),
    ("svrn/crates/sovereign-daemon/tests/main.rs", "crates/ceek-serve/tests/main.rs"),
    ("svrn/crates/sovereign-daemon/tests/main/common/mod.rs", "crates/ceek-serve/tests/main/common/mod.rs"),
    ("svrn/crates/sovereign-daemon/tests/main/research_surface_e2e.rs", "crates/ceek-serve/tests/main/research_surface_e2e.rs"),
    # -- sovereign-core's own small modules the loop and the gate name --
    ("svrn/crates/sovereign-core/src/role.rs", "crates/sovereign-core/src/role.rs"),
    ("svrn/crates/sovereign-core/src/title.rs", "crates/sovereign-core/src/title.rs"),
    # -- the gate/quote-align slices (LIVE_INVENTORY's Evidence row: the DR's
    #    gate/quote-align; their unit is sovereign-core). The reached gate
    #    slice lands (judge/census/config/value-presence/sealed-search);
    #    the Runtime-held orchestration half is the named cut.
    ("svrn/crates/sovereign-core/src/quote_verification.rs", "crates/sovereign-core/src/quote_verification.rs"),
    ("svrn/crates/sovereign-core/src/quote_verification/tests.rs", "crates/sovereign-core/src/quote_verification/tests.rs"),
    ("svrn/crates/sovereign-core/src/runtime/quote_surface.rs", "crates/sovereign-core/src/runtime/quote_surface.rs"),
    ("svrn/crates/sovereign-core/src/runtime/evidence.rs", "crates/sovereign-core/src/runtime/evidence.rs"),
    ("svrn/crates/sovereign-core/src/runtime/evidence/dominance_tests.rs", "crates/sovereign-core/src/runtime/evidence/dominance_tests.rs"),
    ("svrn/crates/sovereign-core/src/runtime/text_utils.rs", "crates/sovereign-core/src/runtime/text_utils.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/native_grounding/mod.rs", "crates/sovereign-core/src/runtime/grounding/native_grounding/mod.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/native_grounding/segments.rs", "crates/sovereign-core/src/runtime/grounding/native_grounding/segments.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/native_grounding/span_resolver.rs", "crates/sovereign-core/src/runtime/grounding/native_grounding/span_resolver.rs"),
    # verbatim data embeds (include_str!; provenance here only)
    ("svrn/crates/sovereign-core/tests/golden/drb1-t2-fetch/brocku-title.pdf", "crates/sovereign-core/tests/golden/drb1-t2-fetch/brocku-title.pdf"),
    ("shared/crates/sovereign-contracts/src/tests/setup_config.rs", "crates/sovereign-contracts/src/tests/setup_config.rs"),
    ("shared/crates/sovereign-contracts/src/tests/setup_config_defaults.rs", "crates/sovereign-contracts/src/tests/setup_config_defaults.rs"),
    ("shared/crates/sovereign-contracts/src/tests/setup_config_daemon_url.rs", "crates/sovereign-contracts/src/tests/setup_config_daemon_url.rs"),
    # -- the contract union slice: sovereign-contracts carries ONE copy; the
    #    as-found in-crate copies in sovereign-core are deleted this row --
    ("shared/crates/sovereign-contracts/src/error.rs", "crates/sovereign-contracts/src/error.rs"),
    ("shared/crates/sovereign-contracts/src/egress.rs", "crates/sovereign-contracts/src/egress.rs"),
    ("shared/crates/sovereign-contracts/src/rebrand.rs", "crates/sovereign-contracts/src/rebrand.rs"),
    ("shared/crates/sovereign-contracts/src/setup_config.rs", "crates/sovereign-contracts/src/setup_config.rs"),
    ("shared/crates/sovereign-contracts/src/setup_config_env.rs", "crates/sovereign-contracts/src/setup_config_env.rs"),
    ("shared/crates/sovereign-contracts/src/setup_config_present.rs", "crates/sovereign-contracts/src/setup_config_present.rs"),
    ("shared/crates/sovereign-contracts/src/setup_config_served.rs", "crates/sovereign-contracts/src/setup_config_served.rs"),
    ("shared/crates/sovereign-contracts/src/setup_config_iroh.rs", "crates/sovereign-contracts/src/setup_config_iroh.rs"),
    ("shared/crates/sovereign-contracts/src/memory_config.rs", "crates/sovereign-contracts/src/memory_config.rs"),
    ("shared/crates/sovereign-contracts/src/slot_policy.rs", "crates/sovereign-contracts/src/slot_policy.rs"),
    ("shared/crates/sovereign-contracts/src/traits.rs", "crates/sovereign-contracts/src/traits.rs"),
    ("shared/crates/sovereign-contracts/src/traits/routing.rs", "crates/sovereign-contracts/src/traits/routing.rs"),
    ("shared/crates/sovereign-contracts/src/traits/fixtures.rs", "crates/sovereign-contracts/src/traits/fixtures.rs"),
    ("shared/crates/sovereign-contracts/src/observer.rs", "crates/sovereign-contracts/src/observer.rs"),
    ("shared/crates/sovereign-contracts/src/local_inference.rs", "crates/sovereign-contracts/src/local_inference.rs"),
    ("shared/crates/sovereign-contracts/src/health.rs", "crates/sovereign-contracts/src/health.rs"),
    ("shared/crates/sovereign-contracts/src/skills.rs", "crates/sovereign-contracts/src/skills.rs"),
    ("shared/crates/sovereign-contracts/src/intent_policy.rs", "crates/sovereign-contracts/src/intent_policy.rs"),
    ("shared/crates/sovereign-contracts/src/mcp_config.rs", "crates/sovereign-contracts/src/mcp_config.rs"),
    ("shared/crates/sovereign-contracts/src/guest_pages.rs", "crates/sovereign-contracts/src/guest_pages.rs"),
    ("shared/crates/sovereign-contracts/src/tool_bundle.rs", "crates/sovereign-contracts/src/tool_bundle.rs"),
    ("shared/crates/sovereign-contracts/src/registry.rs", "crates/sovereign-contracts/src/registry.rs"),
    ("shared/crates/sovereign-contracts/src/tool_result_cache.rs", "crates/sovereign-contracts/src/tool_result_cache.rs"),
    ("shared/crates/sovereign-contracts/src/engine_config.rs", "crates/sovereign-contracts/src/engine_config.rs"),
    ("shared/crates/sovereign-contracts/src/recipe/mod.rs", "crates/sovereign-contracts/src/recipe/mod.rs"),
    ("shared/crates/sovereign-contracts/src/recipe/notes.rs", "crates/sovereign-contracts/src/recipe/notes.rs"),
    ("shared/crates/sovereign-contracts/src/recipe/paths.rs", "crates/sovereign-contracts/src/recipe/paths.rs"),
    ("shared/crates/sovereign-contracts/src/recipe/project.rs", "crates/sovereign-contracts/src/recipe/project.rs"),
    ("shared/crates/sovereign-contracts/src/recipe/registry.rs", "crates/sovereign-contracts/src/recipe/registry.rs"),
    ("shared/crates/sovereign-contracts/src/recipe/testing.rs", "crates/sovereign-contracts/src/recipe/testing.rs"),
    ("shared/crates/sovereign-contracts/src/recipe/url_template.rs", "crates/sovereign-contracts/src/recipe/url_template.rs"),
    ("shared/crates/sovereign-contracts/src/recipe/json_to_toml.rs", "crates/sovereign-contracts/src/recipe/json_to_toml.rs"),
    # verbatim data embeds (include_str!; provenance here only)
    ("shared/crates/sovereign-contracts/src/skills_data/inner-work.toml", "crates/sovereign-contracts/src/skills_data/inner-work.toml"),
    ("shared/crates/sovereign-contracts/src/skills_data/recipe-author.toml", "crates/sovereign-contracts/src/skills_data/recipe-author.toml"),
    ("shared/crates/sovereign-contracts/src/guest_pages/ring_shim.js", "crates/sovereign-contracts/src/guest_pages/ring_shim.js"),
    ("shared/crates/sovereign-contracts/src/guest_pages/shim.rs", "crates/sovereign-contracts/src/guest_pages/shim.rs"),
    # -- the contract types, whole (upstream types/mod.rs is the record; the
    #    lift-build trim's cut lines are restored by the union) --
    ("shared/crates/sovereign-contracts/src/types/mod.rs", "crates/sovereign-contracts/src/types/mod.rs"),
    ("shared/crates/sovereign-contracts/src/types/answer_doc.rs", "crates/sovereign-contracts/src/types/answer_doc.rs"),
    ("shared/crates/sovereign-contracts/src/types/approval.rs", "crates/sovereign-contracts/src/types/approval.rs"),
    ("shared/crates/sovereign-contracts/src/types/conversation.rs", "crates/sovereign-contracts/src/types/conversation.rs"),
    ("shared/crates/sovereign-contracts/src/types/custody.rs", "crates/sovereign-contracts/src/types/custody.rs"),
    ("shared/crates/sovereign-contracts/src/types/document.rs", "crates/sovereign-contracts/src/types/document.rs"),
    ("shared/crates/sovereign-contracts/src/types/edit_slot.rs", "crates/sovereign-contracts/src/types/edit_slot.rs"),
    ("shared/crates/sovereign-contracts/src/types/epistemic.rs", "crates/sovereign-contracts/src/types/epistemic.rs"),
    ("shared/crates/sovereign-contracts/src/types/grounding_journal.rs", "crates/sovereign-contracts/src/types/grounding_journal.rs"),
    ("shared/crates/sovereign-contracts/src/types/grounding_journal_tests.rs", "crates/sovereign-contracts/src/types/grounding_journal_tests.rs"),
    ("shared/crates/sovereign-contracts/src/types/grounding_verdict.rs", "crates/sovereign-contracts/src/types/grounding_verdict.rs"),
    ("shared/crates/sovereign-contracts/src/types/journal.rs", "crates/sovereign-contracts/src/types/journal.rs"),
    ("shared/crates/sovereign-contracts/src/types/narration.rs", "crates/sovereign-contracts/src/types/narration.rs"),
    ("shared/crates/sovereign-contracts/src/types/next_edit_journal.rs", "crates/sovereign-contracts/src/types/next_edit_journal.rs"),
    ("shared/crates/sovereign-contracts/src/types/projection.rs", "crates/sovereign-contracts/src/types/projection.rs"),
    ("shared/crates/sovereign-contracts/src/types/routing.rs", "crates/sovereign-contracts/src/types/routing.rs"),
    ("shared/crates/sovereign-contracts/src/types/search_privacy.rs", "crates/sovereign-contracts/src/types/search_privacy.rs"),
    ("shared/crates/sovereign-contracts/src/types/stage_attribution.rs", "crates/sovereign-contracts/src/types/stage_attribution.rs"),
    ("shared/crates/sovereign-contracts/src/types/tool_context.rs", "crates/sovereign-contracts/src/types/tool_context.rs"),
    ("shared/crates/sovereign-contracts/src/types/turn.rs", "crates/sovereign-contracts/src/types/turn.rs"),
    ("shared/crates/sovereign-contracts/src/types/ui.rs", "crates/sovereign-contracts/src/types/ui.rs"),
    # -- the wire, whole minus the three re-homed family modules (named in
    #    the record) --
    ("shared/crates/sovereign-contracts/src/daemon_wire/assets.rs", "crates/sovereign-contracts/src/daemon_wire/assets.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/atlas_walk.rs", "crates/sovereign-contracts/src/daemon_wire/atlas_walk.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/build_stamp.rs", "crates/sovereign-contracts/src/daemon_wire/build_stamp.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/chat_activity.rs", "crates/sovereign-contracts/src/daemon_wire/chat_activity.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/conv_tiered.rs", "crates/sovereign-contracts/src/daemon_wire/conv_tiered.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/documents.rs", "crates/sovereign-contracts/src/daemon_wire/documents.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/local_corpus.rs", "crates/sovereign-contracts/src/daemon_wire/local_corpus.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/local_corpus/clusterer.rs", "crates/sovereign-contracts/src/daemon_wire/local_corpus/clusterer.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/local_corpus/config.rs", "crates/sovereign-contracts/src/daemon_wire/local_corpus/config.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/local_corpus/git.rs", "crates/sovereign-contracts/src/daemon_wire/local_corpus/git.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/local_corpus/manager.rs", "crates/sovereign-contracts/src/daemon_wire/local_corpus/manager.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/local_corpus/pre_scanner.rs", "crates/sovereign-contracts/src/daemon_wire/local_corpus/pre_scanner.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/local_corpus/preview.rs", "crates/sovereign-contracts/src/daemon_wire/local_corpus/preview.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/local_corpus/progress.rs", "crates/sovereign-contracts/src/daemon_wire/local_corpus/progress.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/local_corpus/writeback.rs", "crates/sovereign-contracts/src/daemon_wire/local_corpus/writeback.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/mesh.rs", "crates/sovereign-contracts/src/daemon_wire/mesh.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/meshapp.rs", "crates/sovereign-contracts/src/daemon_wire/meshapp.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/provenance.rs", "crates/sovereign-contracts/src/daemon_wire/provenance.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/rails_status.rs", "crates/sovereign-contracts/src/daemon_wire/rails_status.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/recipe_projects.rs", "crates/sovereign-contracts/src/daemon_wire/recipe_projects.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/recipes.rs", "crates/sovereign-contracts/src/daemon_wire/recipes.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/sec_coverage.rs", "crates/sovereign-contracts/src/daemon_wire/sec_coverage.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/setup_plan.rs", "crates/sovereign-contracts/src/daemon_wire/setup_plan.rs"),
    ("shared/crates/sovereign-contracts/src/daemon_wire/workflows.rs", "crates/sovereign-contracts/src/daemon_wire/workflows.rs"),
    # -- oicp-types adds the loop's closure names --
    ("shared/crates/oicp-types/src/origin.rs", "crates/oicp-types/src/origin.rs"),
    ("shared/crates/oicp-types/src/origin/registration.rs", "crates/oicp-types/src/origin/registration.rs"),
    ("shared/crates/oicp-types/src/capabilities.rs", "crates/oicp-types/src/capabilities.rs"),
    ("shared/crates/oicp-types/src/inference_service.rs", "crates/oicp-types/src/inference_service.rs"),
    # -- host-kit: the jobs + shell slices the DR's HTTP surface reaches --
    ("shared/crates/host-kit/src/jobs.rs", "crates/host-kit/src/jobs.rs"),
    ("shared/crates/host-kit/src/locality.rs", "crates/host-kit/src/locality.rs"),
    ("shared/crates/host-kit/src/shell.rs", "crates/host-kit/src/shell.rs"),
    ("shared/crates/host-kit/src/shell/files.rs", "crates/host-kit/src/shell/files.rs"),
    ("shared/crates/host-kit/src/shell/guard.rs", "crates/host-kit/src/shell/guard.rs"),
    ("shared/crates/host-kit/src/shell/tests.rs", "crates/host-kit/src/shell/tests.rs"),
    # -- sovereign-tools-base: the web::search + web::extract slice the DR's
    #    port drives (LIVE_INVENTORY §2: "lift the slices, not the crates") --
    ("svrn/crates/sovereign-tools-base/src/lib.rs", "crates/sovereign-tools-base/src/lib.rs"),
    ("svrn/crates/sovereign-tools-base/src/web/mod.rs", "crates/sovereign-tools-base/src/web/mod.rs"),
    ("svrn/crates/sovereign-tools-base/src/web/extract.rs", "crates/sovereign-tools-base/src/web/extract.rs"),
    ("svrn/crates/sovereign-tools-base/src/web/search/mod.rs", "crates/sovereign-tools-base/src/web/search/mod.rs"),
    ("svrn/crates/sovereign-tools-base/src/web/search/backend_trait.rs", "crates/sovereign-tools-base/src/web/search/backend_trait.rs"),
    ("svrn/crates/sovereign-tools-base/src/web/search/orchestrator.rs", "crates/sovereign-tools-base/src/web/search/orchestrator.rs"),
    ("svrn/crates/sovereign-tools-base/src/web/search/configured.rs", "crates/sovereign-tools-base/src/web/search/configured.rs"),
    ("svrn/crates/sovereign-tools-base/src/web/search/assets.rs", "crates/sovereign-tools-base/src/web/search/assets.rs"),
    # verbatim data embed (include_str!; provenance here only)
    ("svrn/crates/sovereign-tools-base/src/web/search/assets/default_backends.toml", "crates/sovereign-tools-base/src/web/search/assets/default_backends.toml"),
    # cec-rc1-reach (zoracite rc1-root-causes, row rc1-reach): extract_stage's
    #    text half, from upstream sovereign-tools into sovereign-tools-base,
    #    where the operator placed it rather than a new crate
    ("svrn/crates/sovereign-tools/src/local_corpus/extract_stage.rs", "crates/sovereign-tools-base/src/local_corpus/extract_stage.rs"),
    # port-ingest-port (LIVE_INVENTORY decision 6, reversed 2026-10-22): the
    # IngestPort contract and its supertraits (corpus-index ingest_port: the
    # merge and newsworthy families beside daemon.rs, now whole) and
    # CorpusEngine's impls (engine/daemon_port.rs, engine/tool_ports.rs), with
    # the closure the impls call: status, testing, canonical_sync, the whole
    # sharding file, update/delta, alignment_projector, provider_inference.
    # Not lifted, each named at its site: the ingest_port test doubles,
    # update/newsworthy_watcher and the old meta_atlas (LIVE_INVENTORY §2) —
    # the port methods that reach them refuse by name; update/watch.rs is
    # treesitter-gated (never compiled here) and lands only so rustfmt can
    # resolve the module. The conformance fixture inline_recipe_e2e reads is
    # vendored under tests/fixtures/ like its siblings.
    ("shared/crates/corpus-index/src/ingest_port/merge.rs", "crates/corpus-index/src/ingest_port/merge.rs"),
    ("shared/crates/corpus-index/src/ingest_port/newsworthy.rs", "crates/corpus-index/src/ingest_port/newsworthy.rs"),
    ("ingest/crates/corpus-engine/src/alignment_projector.rs", "crates/corpus-engine/src/alignment_projector.rs"),
    ("ingest/crates/corpus-engine/src/canonical_sync.rs", "crates/corpus-engine/src/canonical_sync.rs"),
    ("ingest/crates/corpus-engine/src/engine/status.rs", "crates/corpus-engine/src/engine/status.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/provider_inference.rs", "crates/corpus-engine/src/enrichment/provider_inference.rs"),
    ("ingest/crates/corpus-engine/src/testing.rs", "crates/corpus-engine/src/testing.rs"),
    ("ingest/crates/corpus-engine/src/update/mod.rs", "crates/corpus-engine/src/update/mod.rs"),
    ("ingest/crates/corpus-engine/src/update/delta.rs", "crates/corpus-engine/src/update/delta.rs"),
    ("ingest/crates/corpus-engine/src/update/delta_tests.rs", "crates/corpus-engine/src/update/delta_tests.rs"),
    ("ingest/crates/corpus-engine/src/update/watch.rs", "crates/corpus-engine/src/update/watch.rs"),
    ("ingest/crates/corpus-engine/tests/main/composed_ingest_port_parity.rs", "crates/corpus-engine/tests/main/composed_ingest_port_parity.rs"),
    ("ingest/crates/corpus-engine/tests/main/daemon_port_parity.rs", "crates/corpus-engine/tests/main/daemon_port_parity.rs"),
    ("ingest/crates/corpus-engine/tests/main/fold_merge_port_parity.rs", "crates/corpus-engine/tests/main/fold_merge_port_parity.rs"),
    ("ingest/crates/corpus-engine/tests/main/inline_recipe_e2e.rs", "crates/corpus-engine/tests/main/inline_recipe_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/install_lifecycle_port_parity.rs", "crates/corpus-engine/tests/main/install_lifecycle_port_parity.rs"),
    ("ingest/crates/corpus-engine/tests/main/local_corpus_port_parity.rs", "crates/corpus-engine/tests/main/local_corpus_port_parity.rs"),
    ("ingest/crates/corpus-engine/tests/main/partition_merge_port_parity.rs", "crates/corpus-engine/tests/main/partition_merge_port_parity.rs"),
    ("ingest/crates/corpus-engine/tests/main/recipe_install_port.rs", "crates/corpus-engine/tests/main/recipe_install_port.rs"),
    ("ingest/crates/corpus-engine/tests/main/recipe_templates.rs", "crates/corpus-engine/tests/main/recipe_templates.rs"),
    ("ingest/crates/corpus-engine/tests/main/sharding_round_trip_e2e.rs", "crates/corpus-engine/tests/main/sharding_round_trip_e2e.rs"),
    ("ingest/crates/corpus-engine/tests/main/text_store_e2e.rs", "crates/corpus-engine/tests/main/text_store_e2e.rs"),
    ("cmnwlth/crates/oicp-conformance/fixture/library.recipe.toml", "crates/corpus-engine/tests/fixtures/oicp-conformance/library.recipe.toml"),
    # port-corpus-routes: corpus-index's IngestPortDouble (feature
    # `test-doubles`), which the ceek-serve route e2e tests drive.
    ("shared/crates/corpus-index/src/ingest_port/double.rs", "crates/corpus-index/src/ingest_port/double.rs"),
    ("shared/crates/corpus-index/src/ingest_port/double/daemon.rs", "crates/corpus-index/src/ingest_port/double/daemon.rs"),
    ("shared/crates/corpus-index/src/ingest_port/double/leaf_backed.rs", "crates/corpus-index/src/ingest_port/double/leaf_backed.rs"),
    ("svrn/crates/sovereign-daemon/src/search_stage.rs", "crates/ceek-serve/src/search_stage.rs"),
    # port-corpus-routes: the knowledge search route and its closure — the
    # evidence hub, records-by-identifier, the sentence index, client_router
    # (cut to the lifted routes), the caller's principal and scope, the
    # sentence splitter — with oicp_search_e2e and its fixture library.
    ("svrn/crates/sovereign-daemon/src/oicp_evidence.rs", "crates/ceek-serve/src/oicp_evidence.rs"),
    ("svrn/crates/sovereign-daemon/src/records_by_identifier.rs", "crates/ceek-serve/src/records_by_identifier.rs"),
    ("svrn/crates/sovereign-daemon/src/records_by_identifier/csl.rs", "crates/ceek-serve/src/records_by_identifier/csl.rs"),
    ("svrn/crates/sovereign-daemon/src/records_by_identifier/recorded.rs", "crates/ceek-serve/src/records_by_identifier/recorded.rs"),
    ("svrn/crates/sovereign-daemon/src/records_by_identifier/retry.rs", "crates/ceek-serve/src/records_by_identifier/retry.rs"),
    ("svrn/crates/sovereign-daemon/src/records_by_identifier/tests.rs", "crates/ceek-serve/src/records_by_identifier/tests.rs"),
    ("svrn/crates/sovereign-daemon/src/records_by_identifier/vendors.rs", "crates/ceek-serve/src/records_by_identifier/vendors.rs"),
    ("svrn/crates/sovereign-daemon/src/sentence_index.rs", "crates/ceek-serve/src/sentence_index.rs"),
    ("svrn/crates/sovereign-daemon/src/sentence_index/config.rs", "crates/ceek-serve/src/sentence_index/config.rs"),
    ("svrn/crates/sovereign-daemon/src/sentence_index/queue.rs", "crates/ceek-serve/src/sentence_index/queue.rs"),
    ("svrn/crates/sovereign-daemon/src/sentence_index/queue_tests.rs", "crates/ceek-serve/src/sentence_index/queue_tests.rs"),
    ("svrn/crates/sovereign-daemon/src/sentence_index/scan.rs", "crates/ceek-serve/src/sentence_index/scan.rs"),
    ("svrn/crates/sovereign-daemon/src/sentence_index/store.rs", "crates/ceek-serve/src/sentence_index/store.rs"),
    ("svrn/crates/sovereign-daemon/src/sentence_index/worker.rs", "crates/ceek-serve/src/sentence_index/worker.rs"),
    ("svrn/crates/sovereign-daemon/src/sentence_index/wrapper.rs", "crates/ceek-serve/src/sentence_index/wrapper.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_knowledge_sentences.rs", "crates/ceek-serve/src/routes_knowledge_sentences.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_knowledge.rs", "crates/ceek-serve/src/routes_knowledge.rs"),
    ("svrn/crates/sovereign-daemon/src/server.rs", "crates/ceek-serve/src/server.rs"),
    ("svrn/crates/sovereign-daemon/data/record_resolvers.toml", "crates/ceek-serve/data/record_resolvers.toml"),
    ("svrn/crates/sovereign-daemon/data/sentence_search.toml", "crates/ceek-serve/data/sentence_search.toml"),
    ("svrn/crates/sovereign-daemon/tests/fixtures/records/crossref_10.1002_andp.19053221004.json", "crates/ceek-serve/tests/fixtures/records/crossref_10.1002_andp.19053221004.json"),
    ("svrn/crates/sovereign-daemon/tests/fixtures/records/crossref_10.1038_sdata.2016.18.json", "crates/ceek-serve/tests/fixtures/records/crossref_10.1038_sdata.2016.18.json"),
    ("svrn/crates/sovereign-daemon/tests/fixtures/records/crossref_unresolvable.txt", "crates/ceek-serve/tests/fixtures/records/crossref_unresolvable.txt"),
    ("svrn/crates/sovereign-daemon/tests/fixtures/records/golden_fair-principles.json", "crates/ceek-serve/tests/fixtures/records/golden_fair-principles.json"),
    ("svrn/crates/sovereign-daemon/tests/fixtures/records/golden_sicp.json", "crates/ceek-serve/tests/fixtures/records/golden_sicp.json"),
    ("svrn/crates/sovereign-daemon/tests/fixtures/records/open_library_9780262510875.json", "crates/ceek-serve/tests/fixtures/records/open_library_9780262510875.json"),
    ("svrn/crates/sovereign-daemon/tests/fixtures/records/open_library_9780999999990.json", "crates/ceek-serve/tests/fixtures/records/open_library_9780999999990.json"),
    ("cmnwlth/crates/oicp-conformance/fixture/library.json", "crates/ceek-serve/tests/fixtures/oicp-conformance/library.json"),
    ("svrn/crates/sovereign-daemon/tests/main/common/fixture_library.rs", "crates/ceek-serve/tests/main/common/fixture_library.rs"),
    ("svrn/crates/sovereign-daemon/tests/main/oicp_search_e2e.rs", "crates/ceek-serve/tests/main/oicp_search_e2e.rs"),
    ("svrn/crates/sovereign-core/src/context.rs", "crates/sovereign-core/src/context.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/specifics.rs", "crates/dr-core/src/runtime/grounding/specifics.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/specifics_bound.rs", "crates/dr-core/src/runtime/grounding/specifics_bound.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/specifics_spelled.rs", "crates/dr-core/src/runtime/grounding/specifics_spelled.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/specifics_tests.rs", "crates/dr-core/src/runtime/grounding/specifics_tests.rs"),
    ("shared/crates/sovereign-contracts/src/principal.rs", "crates/sovereign-contracts/src/principal.rs"),
    ("shared/crates/sovereign-contracts/src/request_priority.rs", "crates/sovereign-contracts/src/request_priority.rs"),
    # port-corpus-routes: capabilities, install/progress/recipe test over the
    # install path (routes_internal cut to it), the stored text and align,
    # with oicp_install_recipe_e2e and oicp_records_e2e.
    ("svrn/crates/sovereign-daemon/src/routes_oicp.rs", "crates/ceek-serve/src/routes_oicp.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_oicp_ingest.rs", "crates/ceek-serve/src/routes_oicp_ingest.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_oicp_text.rs", "crates/ceek-serve/src/routes_oicp_text.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_oicp_align.rs", "crates/ceek-serve/src/routes_oicp_align.rs"),
    ("svrn/crates/sovereign-daemon/src/hosted_ingest.rs", "crates/ceek-serve/src/hosted_ingest.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_internal/mod.rs", "crates/ceek-serve/src/routes_internal/mod.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_internal/corpus_attempt.rs", "crates/ceek-serve/src/routes_internal/corpus_attempt.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_internal/corpus_ingest.rs", "crates/ceek-serve/src/routes_internal/corpus_ingest.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_internal/corpus_install.rs", "crates/ceek-serve/src/routes_internal/corpus_install.rs"),
    ("cmnwlth/crates/oicp-conformance/fixture/records.json", "crates/ceek-serve/tests/fixtures/oicp-conformance/records.json"),
    ("svrn/crates/sovereign-daemon/tests/main/oicp_install_recipe_e2e.rs", "crates/ceek-serve/tests/main/oicp_install_recipe_e2e.rs"),
    ("svrn/crates/sovereign-daemon/tests/main/oicp_records_e2e.rs", "crates/ceek-serve/tests/main/oicp_records_e2e.rs"),
    ("cmnwlth/crates/oicp-conformance/fixture/headings.json", "crates/ceek-serve/tests/fixtures/oicp-conformance/headings.json"),
    ("svrn/crates/sovereign-daemon/tests/main/oicp_locator_e2e.rs", "crates/ceek-serve/tests/main/oicp_locator_e2e.rs"),
    ("svrn/crates/sovereign-daemon/tests/main/common/service_double.rs", "crates/ceek-serve/tests/main/common/service_double.rs"),
    ("svrn/crates/sovereign-daemon/tests/main/oicp_sentences_e2e.rs", "crates/ceek-serve/tests/main/oicp_sentences_e2e.rs"),
    # port-evidence-routes: verify and its correction route, the opinion rule
    # and the claim journal, the grounding replay seam the checker calls, with
    # oicp_align_e2e, oicp_verify_e2e, oicp_evidence_e2e and
    # oicp_verify_sentences_e2e.
    ("svrn/crates/sovereign-daemon/tests/main/oicp_align_e2e.rs", "crates/ceek-serve/tests/main/oicp_align_e2e.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_oicp_verify.rs", "crates/ceek-serve/src/routes_oicp_verify.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_oicp_verify_journal.rs", "crates/ceek-serve/src/routes_oicp_verify_journal.rs"),
    ("svrn/crates/sovereign-daemon/src/routes_oicp_verify_opinion.rs", "crates/ceek-serve/src/routes_oicp_verify_opinion.rs"),
    ("svrn/crates/sovereign-daemon/data/opinion_markers.toml", "crates/ceek-serve/data/opinion_markers.toml"),
    ("shared/crates/sovereign-contracts/src/admission_wire.rs", "crates/sovereign-contracts/src/admission_wire.rs"),
    ("shared/crates/sovereign-contracts/src/admission_wire/tests.rs", "crates/sovereign-contracts/src/admission_wire/tests.rs"),
    ("svrn/crates/sovereign-core/src/runtime/grounding/replay.rs", "crates/dr-core/src/runtime/grounding/replay.rs"),
    ("cmnwlth/crates/oicp-conformance/fixture/claims.json", "crates/ceek-serve/tests/fixtures/oicp-conformance/claims.json"),
    ("svrn/crates/sovereign-daemon/tests/main/common/concept_embedder.rs", "crates/ceek-serve/tests/main/common/concept_embedder.rs"),
    ("svrn/crates/sovereign-daemon/tests/main/oicp_verify_e2e.rs", "crates/ceek-serve/tests/main/oicp_verify_e2e.rs"),
    ("svrn/crates/sovereign-daemon/tests/main/oicp_verify_sentences_e2e.rs", "crates/ceek-serve/tests/main/oicp_verify_sentences_e2e.rs"),
    ("cmnwlth/crates/oicp-conformance/fixture/library.recipe.toml", "crates/ceek-serve/tests/fixtures/oicp-conformance/library.recipe.toml"),
    ("svrn/crates/sovereign-daemon/tests/main/oicp_evidence_e2e.rs", "crates/ceek-serve/tests/main/oicp_evidence_e2e.rs"),
    # port-serve-compose: `ceek-serve --data-dir` composes the engine through
    # ingest's face (cut to `compose`), with `local_inference` the OpenAI
    # passthrough over the model service and the FIM renderer it forwards
    # through.
    ("ingest/crates/corpus-engine/src/face.rs", "crates/corpus-engine/src/face.rs"),
    ("shared/crates/oicp-client/src/openai_passthrough.rs", "crates/oicp-client/src/openai_passthrough.rs"),
    ("shared/crates/oicp-client/src/openai_passthrough_tests.rs", "crates/oicp-client/src/openai_passthrough_tests.rs"),
    ("shared/crates/sovereign-contracts/src/fim_http.rs", "crates/sovereign-contracts/src/fim_http.rs"),
    # ceek-enrich: the enrichment host the lift dropped with sovereign-pipeline
    # (LIFT_PLAN "Drop: the authoring/CLI"), cut to init's from-corpus path so
    # the default path runs with no svrn binary.
    ("ingest/crates/sovereign-pipeline/src/enrich_cmd/init.rs", "crates/ceek-enrich/src/init.rs"),
    # sep-eval: the bench core's bank and strict scorers (docs/SEP_EVAL_PLAN.md
    # steps 1 and 2). score.rs carries two source rows: the strict matcher and
    # source scorer from the bench's score.rs, and keyword_tokens from the
    # shared eval_bank.
    ("bench/lanes/sep/questions.toml", "quality/sep-eval/bank.toml"),
    ("bench/lanes/sep/summarize_obscure.toml", "quality/sep-eval/obscure_bank.toml"),
    ("bench/crates/sovereign-cli-bench/src/eval_cmd/score.rs", "crates/sep-eval/src/score.rs"),
    ("bench/crates/sovereign-cli-bench/src/eval_cmd/score.rs", "crates/sep-eval/src/judge.rs"),
    ("shared/crates/sovereign-contracts/src/eval_bank.rs", "crates/sep-eval/src/score.rs"),
    # lift-scip: the SCIP call graph and exporter dispatch, lifted whole
    # (operator, 2026-12-04: "Fork", reversing docs/LIVE_INVENTORY.md §5's
    # rewrite-as-E1). Its consumers outside the engine (daemon, CLI, desktop,
    # code/crates/*, the watcher) are not lifted.
    ("shared/crates/corpus-engine-scip/Cargo.toml", "crates/corpus-engine-scip/Cargo.toml"),
    ("shared/crates/corpus-engine-scip/examples/wiring_drift_probe.rs", "crates/corpus-engine-scip/examples/wiring_drift_probe.rs"),
    ("shared/crates/corpus-engine-scip/src/arch_metrics.rs", "crates/corpus-engine-scip/src/arch_metrics.rs"),
    ("shared/crates/corpus-engine-scip/src/capability_map.rs", "crates/corpus-engine-scip/src/capability_map.rs"),
    ("shared/crates/corpus-engine-scip/src/converge.rs", "crates/corpus-engine-scip/src/converge.rs"),
    ("shared/crates/corpus-engine-scip/src/descriptor.rs", "crates/corpus-engine-scip/src/descriptor.rs"),
    ("shared/crates/corpus-engine-scip/src/error.rs", "crates/corpus-engine-scip/src/error.rs"),
    ("shared/crates/corpus-engine-scip/src/lib.rs", "crates/corpus-engine-scip/src/lib.rs"),
    ("shared/crates/corpus-engine-scip/src/lsp_tier.rs", "crates/corpus-engine-scip/src/lsp_tier.rs"),
    ("shared/crates/corpus-engine-scip/src/merged_graph.rs", "crates/corpus-engine-scip/src/merged_graph.rs"),
    ("shared/crates/corpus-engine-scip/src/off_worker.rs", "crates/corpus-engine-scip/src/off_worker.rs"),
    ("shared/crates/corpus-engine-scip/src/off_worker_tests.rs", "crates/corpus-engine-scip/src/off_worker_tests.rs"),
    ("shared/crates/corpus-engine-scip/src/path_scope.rs", "crates/corpus-engine-scip/src/path_scope.rs"),
    ("shared/crates/corpus-engine-scip/src/roles.rs", "crates/corpus-engine-scip/src/roles.rs"),
    ("shared/crates/corpus-engine-scip/src/scip_export.rs", "crates/corpus-engine-scip/src/scip_export.rs"),
    ("shared/crates/corpus-engine-scip/src/scip_graph_edges.rs", "crates/corpus-engine-scip/src/scip_graph_edges.rs"),
    ("shared/crates/corpus-engine-scip/src/scip_graph_lookup.rs", "crates/corpus-engine-scip/src/scip_graph_lookup.rs"),
    ("shared/crates/corpus-engine-scip/src/scip_graph.rs", "crates/corpus-engine-scip/src/scip_graph.rs"),
    ("shared/crates/corpus-engine-scip/src/scip_proto.rs", "crates/corpus-engine-scip/src/scip_proto.rs"),
    ("shared/crates/corpus-engine-scip/src/shape.rs", "crates/corpus-engine-scip/src/shape.rs"),
    ("shared/crates/corpus-engine-scip/src/tool_path.rs", "crates/corpus-engine-scip/src/tool_path.rs"),
    ("shared/crates/corpus-engine-scip/src/trace.rs", "crates/corpus-engine-scip/src/trace.rs"),
    ("shared/crates/corpus-engine-scip/tests/export_stamp.rs", "crates/corpus-engine-scip/tests/export_stamp.rs"),
    # lift-code-intel: enrichment/code_intel whole (same decision). mod and
    # store compile always, as upstream; scip_source and pass, with
    # error::from_scip, sit behind `code`, upstream's `treesitter`. The two
    # prompts are include_str! data (provenance here only).
    ("ingest/crates/corpus-engine/src/enrichment/code_intel/mod.rs", "crates/corpus-engine/src/enrichment/code_intel/mod.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/code_intel/pass.rs", "crates/corpus-engine/src/enrichment/code_intel/pass.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/code_intel/scip_source.rs", "crates/corpus-engine/src/enrichment/code_intel/scip_source.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/code_intel/store.rs", "crates/corpus-engine/src/enrichment/code_intel/store.rs"),
    ("ingest/crates/corpus-engine/src/enrichment/code_intel/prompts/symbol_enrichment_system.md", "crates/corpus-engine/src/enrichment/code_intel/prompts/symbol_enrichment_system.md"),
    ("ingest/crates/corpus-engine/src/enrichment/code_intel/prompts/type_enrichment_system.md", "crates/corpus-engine/src/enrichment/code_intel/prompts/type_enrichment_system.md"),
    # ui-door (operator, 2026-12-03, "Do it" on docs/UI_LAYER_SPEC.md): the
    # MCP dispatcher, its HTTP framing and their wire vocabulary, which the
    # lift had left upstream. `ceek-enrich mcp` mounts them as the evidence
    # engine's one door.
    ("shared/crates/oicp-types/src/jsonrpc.rs", "crates/oicp-types/src/jsonrpc.rs"),
    ("shared/crates/oicp-types/src/mcp.rs", "crates/oicp-types/src/mcp.rs"),
    ("shared/crates/host-kit/src/mcp.rs", "crates/host-kit/src/mcp.rs"),
    ("shared/crates/host-kit/src/mcp/http.rs", "crates/host-kit/src/mcp/http.rs"),
    ("shared/crates/host-kit/src/mcp/http_tests.rs", "crates/host-kit/src/mcp/http_tests.rs"),
]


if __name__ == "__main__":
    for source, destination in PAIRS:
        print(f"{source} -> {destination}")
