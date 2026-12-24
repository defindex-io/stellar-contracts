/// Scaling factor for basis points (BPS) calculations, where 10,000 BPS represents 100%.
pub(crate) const SCALAR_BPS: i128 = 10_000;

/// Maximum number of strategies per asset.
pub(crate) const MAX_STRATEGIES: u32 = 8;

/// Strategies registry of the network the wasm is built for. The zero address is a
/// placeholder until the registry is deployed: with it, no strategy can be added.
#[cfg(not(feature = "testnet"))]
pub(crate) const STRATEGIES_REGISTRY: &str =
    "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD2KM";
#[cfg(feature = "testnet")]
pub(crate) const STRATEGIES_REGISTRY: &str =
    "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD2KM";
