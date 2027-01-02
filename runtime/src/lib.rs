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

pub mod media;
pub mod input;
pub mod webview;
pub mod storage;
pub mod permissions;
pub mod perf;

pub mod m81_arm64;
pub mod m82_gpu;
pub mod m85_large;
pub mod audio_codec;
pub mod binder_parcel;
pub mod cache;

pub mod sensors;
pub mod net_http;
pub mod notify_ipc;

pub mod gles_dispatch;
pub mod media_dispatch;

#[cfg(feature = "m8-native")]
pub mod m8_bridge;

pub mod ui_skia;
pub mod image_codec;
pub mod ime_input;
pub mod services_host;
pub mod webview_host;

pub mod view_root;
pub mod activity_stack;
pub mod binder_full;
pub mod services_lifecycle;

pub mod drawable_render;
pub mod accessibility;
pub mod anr_trace;
pub mod intent_filter;
pub mod apk_install;
pub mod webview_activity;
pub mod lifecycle_host;
