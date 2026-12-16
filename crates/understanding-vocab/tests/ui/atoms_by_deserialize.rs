// The `Deserialize` door: `AtomsFile` derives `Deserialize` today
// (shared/crates/understanding-vocab/src/atoms.rs:1527), so any caller outside vocab can
// mint one from a string. This fixture COMPILES today; the seal removes the
// derive and flips the assertion to `t.compile_fail`.
use understanding_vocab::atoms::AtomsFile;

fn main() {
    let _file: AtomsFile = serde_json::from_str(r#"{"schema_version":"2.5","atoms":[]}"#).unwrap();
}
// ported from commonwealth-ai shared/crates/understanding-vocab/tests/ui/atoms_by_deserialize.rs@4b029d3d0
