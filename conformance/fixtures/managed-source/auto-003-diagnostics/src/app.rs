// Negative AUTO-003 fixture. The generated wrapper must compile far enough for
// rustc to reach this file, then report the unknown type at the marker below.

/// The injected service is valid; only the handler body is intentionally broken.
#[derive(Default)]
pub struct BrokenService;

/// This handler deliberately names an unknown type. The expected diagnostic is
/// the `MissingType` binding in this file, not the generated wrapper.
pub fn broken(_: &BrokenService) -> String {
    let missing: MissingType = MissingType;
    missing.to_string()
}
