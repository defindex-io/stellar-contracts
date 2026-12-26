/// Scaling factor for basis points (BPS) calculations, where 10,000 BPS represents 100%.
pub(crate) const SCALAR_BPS: i128 = 10_000;

/// Maximum number of strategies per asset.
pub(crate) const MAX_STRATEGIES: u32 = 6;

/// Strategies registry of the network the wasm is built for. No strategy can be added until
/// the registry is deployed at this address.
#[cfg(not(feature = "testnet"))]
pub(crate) const STRATEGIES_REGISTRY: &str =
    "CAXLKD7GQFPTCNNCYV4WURKJUYRAYQUEZFSHUZZP6HJQ2YNSGMV2ESCX";
#[cfg(feature = "testnet")]
pub(crate) const STRATEGIES_REGISTRY: &str =
    "CAPHD4VE2SY5PKFZP77S7WG7QXSK2ADZBNYL4EHUBQUGDYEYYBVPHAKE";
