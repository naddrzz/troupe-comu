# Troupe Comu Engine

Pure-MIT Rust desktop computer-use engine for [Troupe](https://github.com/gnoviawan/troupe) AI agents, extracted and adapted from the MIT-licensed `libs/cua-driver/rust` workspace of [trycua/cua](https://github.com/trycua/cua) (v0.63.3).

## Clean-Room & License Hygiene

- **100% MIT-licensed Rust crates**: `cua-driver-contract`, `cua-driver-core`, `cua-cursor-motion`, `cursor-overlay`, `platform-macos`, `platform-windows`, `platform-linux`, and the Troupe facade crate `troupe-comu-engine`.
- **Zero telemetry / zero non-MIT code**: Upstream telemetry (`cua-telemetry`, `ureq`), agent-setup (`cua-agent-setup`), UniFFI FFI scaffolding (`uniffi`), optional `cua-perception` visual model integration, and redundant CDP `browser_*` tools (owned by Troupe's native `browser` tool) are omitted.
- **Third-party notices**: See [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) and [`OFL-inter.txt`](OFL-inter.txt).
