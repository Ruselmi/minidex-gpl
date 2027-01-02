// SPDX-License-Identifier: GPL-3.0-or-later
//! Minimal Android 17 DEX runtime: DEX v041 reader and a baseline interpreter.

pub mod dex;
pub mod vm;
pub mod android;
pub mod apk;
pub mod res;
pub mod layout_xml;
pub mod inflater;
pub mod render;
pub mod natives_java;
pub mod measure;
pub mod surface;
pub mod jni;
pub mod ipc;
pub mod binder_client;
#[cfg(feature = "m8-native")]
pub mod m8_bridge;
