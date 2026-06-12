// Features must be additive in cargo: if both `zip0` and `zip8` are enabled
// (e.g. `--all-features`), prefer `zip8` instead of failing to compile with
// two conflicting `ZipArchive` definitions.
#[cfg(all(feature = "zip0", not(feature = "zip8")))]
mod zip0;
#[cfg(all(feature = "zip0", not(feature = "zip8")))]
pub use zip0::ZipArchive;

#[cfg(feature = "zip8")]
mod zip8;
#[cfg(feature = "zip8")]
pub use zip8::ZipArchive;
