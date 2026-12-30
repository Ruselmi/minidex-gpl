//! Droiduin's system broker, `droiduin-system`: Binder between apps (Android's system
//! server role for IPC). This library is the part apps and the launcher share with it: the
//! wire protocol and the client side of a connection, the parcel items the activity manager
//! reads, the activity manager's call codes and the host's client of it (`am`), the
//! component index, package visibility rule, install-time permission rule and App Link
//! domain states the launcher shares, the host's client of its account manager, and the
//! location service check the launcher and the hub share. The broker itself is the binary
//! (`src/main.rs`, `src/broker/`).

#[cfg(target_os = "linux")]
pub mod accounts;
#[cfg(target_os = "linux")]
pub mod am;
#[cfg(target_os = "linux")]
pub mod client;
pub mod component_states;
pub mod domains;
pub mod index;
pub mod intent;
#[cfg(target_os = "linux")]
pub mod location_source;
pub mod parcel;
pub mod permissions;
pub mod protocol;
#[cfg(target_os = "linux")]
pub mod security_context;
pub mod visibility;
