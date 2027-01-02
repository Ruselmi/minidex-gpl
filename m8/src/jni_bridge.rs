// SPDX-License-Identifier: GPL-3.0-or-later
//! Guest AArch64 `JavaVM*` and `JNIEnv*` vtable bridge for `minidex-m8`.
//! Exposes real JNI 1.6 function table layouts in guest memory so loaded
//! `lib/arm64-v8a/*.so` libraries can run `JNI_OnLoad`, call `GetEnv`,
//! `FindClass`, `RegisterNatives`, create/read Java strings and int arrays.

use crate::arm64_jit::Arm64CpuState;
use crate::memory::{GuestMemory, PROT_READ, PROT_WRITE};
use anyhow::Result;
use std::collections::HashMap;

pub const JAVA_VM_VA: u64 = 0x7FFE_0000_0000;
pub const JAVA_VM_VTBL_VA: u64 = 0x7FFE_0000_0100;
pub const JNI_ENV_VA: u64 = 0x7FFE_0000_1000;
pub const JNI_ENV_VTBL_VA: u64 = 0x7FFE_0000_1100;
pub const JNI_VERSION_1_6: u64 = 0x0001_0006;
pub const JNI_OK: u64 = 0;
pub const JNI_ABORT: u32 = 2;

#[derive(Clone, Debug, PartialEq)]
pub enum JniObject {
    String(String),
    Class(String),
    IntArray(Vec<i32>),
    Opaque(u64),
}

/// Normalize `"com/example/Foo"` -> `"Lcom/example/Foo;"` (leaves already-formatted descriptors intact).
pub fn normalize_class_desc(raw: &str) -> String {
    let s = raw.trim();
    if s.starts_with('L') && s.ends_with(';') {
        s.to_string()
    } else if s.starts_with('[') {
        s.to_string()
    } else {
        format!("L{};", s.replace('.', "/"))
    }
}

pub struct JniGuestState {
    pub objects: HashMap<u64, JniObject>,
    pub registered_natives: HashMap<(String, String, String), u64>,
    pub global_refs: HashMap<u64, u64>,
    pub method_ids: HashMap<(String, String, String), u64>,
    pub field_ids: HashMap<(String, String, String), u64>,
    pub pending_exception: bool,
    int_array_pins: HashMap<u64, (u64, usize)>,
    next_handle: u64,
    next_global_ref: u64,
    next_member_id: u64,
    pub installed: bool,
    pub onload_calls: u64,
    pub native_calls: u64,
}

impl Default for JniGuestState {
    fn default() -> Self {
        Self::new()
    }
}

impl JniGuestState {
    pub fn new() -> Self {
        Self {
            objects: HashMap::new(),
            registered_natives: HashMap::new(),
            global_refs: HashMap::new(),
            method_ids: HashMap::new(),
            field_ids: HashMap::new(),
            pending_exception: false,
            int_array_pins: HashMap::new(),
            next_handle: 0x0000_0000_0001_0000,
            next_global_ref: 0x0000_0000_0010_0000,
            next_member_id: 0x0000_0000_0020_0000,
            installed: false,
            onload_calls: 0,
            native_calls: 0,
        }
    }

    pub fn alloc_object(&mut self, obj: JniObject) -> u64 {
        let h = self.next_handle;
        self.next_handle += 1;
        self.objects.insert(h, obj);
        h
    }

    pub fn alloc_string(&mut self, s: impl Into<String>) -> u64 {
        self.alloc_object(JniObject::String(s.into()))
    }

    pub fn alloc_class(&mut self, desc: &str) -> u64 {
        self.alloc_object(JniObject::Class(normalize_class_desc(desc)))
    }

    pub fn alloc_int_array(&mut self, values: Vec<i32>) -> u64 {
        self.alloc_object(JniObject::IntArray(values))
    }

    pub fn get_object(&self, handle: u64) -> Option<&JniObject> {
        self.objects.get(&handle)
    }

    /// Install `JavaVM*` and `JNIEnv*` vtables in guest memory backed by HLE trampoline slots.
    pub fn install(&mut self, mem: &mut GuestMemory) -> Result<()> {
        if self.installed {
            return Ok(());
        }
        mem.alloc_at(JAVA_VM_VA, 0x4000, PROT_READ | PROT_WRITE)?;

        // Point JavaVM* -> JavaVM vtable, JNIEnv* -> JNIEnv vtable.
        mem.write_u64(JAVA_VM_VA, JAVA_VM_VTBL_VA)?;
        mem.write_u64(JNI_ENV_VA, JNI_ENV_VTBL_VA)?;

        // JNIInvokeInterface_ (JavaVM vtable) slots.
        let vm_entries: &[(u64, &str)] = &[
            (3, "jni::DestroyJavaVM"),
            (4, "jni::AttachCurrentThread"),
            (5, "jni::DetachCurrentThread"),
            (6, "jni::GetEnv"),
        ];
        for &(idx, sym) in vm_entries {
            let slot = mem.allocate_hle_slot(sym)?;
            mem.write_u64(JAVA_VM_VTBL_VA + idx * 8, slot)?;
        }

        // JNINativeInterface_ (JNIEnv vtable) slots (JNI 1.6 indices).
        let env_entries: &[(u64, &str)] = &[
            (4, "jni::GetVersion"),
            (6, "jni::FindClass"),
            (17, "jni::ExceptionClear"),
            (21, "jni::NewGlobalRef"),
            (22, "jni::DeleteGlobalRef"),
            (23, "jni::DeleteLocalRef"),
            (31, "jni::GetObjectClass"),
            (33, "jni::GetMethodID"),
            (50, "jni::CallIntMethodV"),
            (62, "jni::CallVoidMethodV"),
            (94, "jni::GetFieldID"),
            (113, "jni::GetStaticMethodID"),
            (144, "jni::GetStaticFieldID"),
            (167, "jni::NewStringUTF"),
            (168, "jni::GetStringUTFLength"),
            (169, "jni::GetStringUTFChars"),
            (170, "jni::ReleaseStringUTFChars"),
            (171, "jni::GetArrayLength"),
            (175, "jni::NewIntArray"),
            (187, "jni::GetIntArrayElements"),
            (195, "jni::ReleaseIntArrayElements"),
            (215, "jni::RegisterNatives"),
            (216, "jni::UnregisterNatives"),
            (228, "jni::ExceptionCheck"),
        ];
        for &(idx, sym) in env_entries {
            let slot = mem.allocate_hle_slot(sym)?;
            mem.write_u64(JNI_ENV_VTBL_VA + idx * 8, slot)?;
        }

        self.installed = true;
        Ok(())
    }

    pub fn lookup_registered(&self, class_desc: &str, name: &str, proto: &str) -> Option<u64> {
        let norm = normalize_class_desc(class_desc);
        self.registered_natives
            .get(&(norm, name.to_string(), proto.to_string()))
            .copied()
    }

    /// Dispatch a `jni::*` HLE trampoline call using AAPCS64 arguments (`cpu.x[0..4]`).
    pub fn dispatch(
        &mut self,
        symbol: &str,
        cpu: &mut Arm64CpuState,
        mem: &mut GuestMemory,
    ) -> Option<u64> {
        let ret = match symbol {
            "jni::DestroyJavaVM" | "jni::DetachCurrentThread" => JNI_OK,
            "jni::AttachCurrentThread" => {
                let env_out = cpu.x[1];
                if env_out != 0 {
                    let _ = mem.write_u64(env_out, JNI_ENV_VA);
                }
                JNI_OK
            }
            "jni::GetEnv" => {
                let env_out = cpu.x[1];
                if env_out != 0 {
                    let _ = mem.write_u64(env_out, JNI_ENV_VA);
                }
                JNI_OK
            }
            "jni::GetVersion" => JNI_VERSION_1_6,
            "jni::FindClass" => {
                let name = mem.read_cstr(cpu.x[1], 512).unwrap_or_default();
                if name.is_empty() {
                    0
                } else {
                    self.alloc_class(&name)
                }
            }
            "jni::ExceptionClear" => {
                self.pending_exception = false;
                0
            }
            "jni::ExceptionCheck" => self.pending_exception as u64,
            "jni::NewGlobalRef" => {
                let target = cpu.x[1];
                if target == 0 {
                    0
                } else {
                    let gref = self.next_global_ref;
                    self.next_global_ref += 1;
                    self.global_refs.insert(gref, target);
                    gref
                }
            }
            "jni::DeleteGlobalRef" => {
                self.global_refs.remove(&cpu.x[1]);
                0
            }
            "jni::DeleteLocalRef" => 0,
            "jni::GetObjectClass" => {
                let obj = cpu.x[1];
                let resolved = self.global_refs.get(&obj).copied().unwrap_or(obj);
                match self.objects.get(&resolved) {
                    Some(JniObject::Class(desc)) => {
                        let d = desc.clone();
                        self.alloc_class(&d)
                    }
                    Some(JniObject::String(_)) => self.alloc_class("java/lang/String"),
                    _ => self.alloc_class("java/lang/Object"),
                }
            }
            "jni::GetMethodID" | "jni::GetStaticMethodID" => {
                let cls_handle = self.global_refs.get(&cpu.x[1]).copied().unwrap_or(cpu.x[1]);
                let cls_desc = match self.objects.get(&cls_handle) {
                    Some(JniObject::Class(c)) => c.clone(),
                    _ => "Ljava/lang/Object;".to_string(),
                };
                let name = mem.read_cstr(cpu.x[2], 256).unwrap_or_default();
                let sig = mem.read_cstr(cpu.x[3], 512).unwrap_or_default();
                let key = (cls_desc, name, sig);
                if let Some(&id) = self.method_ids.get(&key) {
                    id
                } else {
                    let id = self.next_member_id;
                    self.next_member_id += 1;
                    self.method_ids.insert(key, id);
                    id
                }
            }
            "jni::GetFieldID" | "jni::GetStaticFieldID" => {
                let cls_handle = self.global_refs.get(&cpu.x[1]).copied().unwrap_or(cpu.x[1]);
                let cls_desc = match self.objects.get(&cls_handle) {
                    Some(JniObject::Class(c)) => c.clone(),
                    _ => "Ljava/lang/Object;".to_string(),
                };
                let name = mem.read_cstr(cpu.x[2], 256).unwrap_or_default();
                let sig = mem.read_cstr(cpu.x[3], 512).unwrap_or_default();
                let key = (cls_desc, name, sig);
                if let Some(&id) = self.field_ids.get(&key) {
                    id
                } else {
                    let id = self.next_member_id;
                    self.next_member_id += 1;
                    self.field_ids.insert(key, id);
                    id
                }
            }
            "jni::CallIntMethodV" | "jni::CallVoidMethodV" => 0,
            "jni::NewStringUTF" => {
                let s = mem.read_cstr(cpu.x[1], 65536).unwrap_or_default();
                self.alloc_string(s)
            }
            "jni::GetStringUTFLength" => match self.objects.get(&cpu.x[1]) {
                Some(JniObject::String(s)) => s.len() as u64,
                _ => 0,
            },
            "jni::GetStringUTFChars" => {
                let is_copy_ptr = cpu.x[2];
                let Some(JniObject::String(s)) = self.objects.get(&cpu.x[1]) else {
                    return Some(0);
                };
                let s = s.clone();
                let va = mem.malloc_simple((s.len() + 1) as u64);
                let _ = mem.write_cstr(va, &s);
                if is_copy_ptr != 0 {
                    let _ = mem.write_u8(is_copy_ptr, 0);
                }
                va
            }
            "jni::ReleaseStringUTFChars" => 0,
            "jni::GetArrayLength" => match self.objects.get(&cpu.x[1]) {
                Some(JniObject::IntArray(v)) => v.len() as u64,
                _ => 0,
            },
            "jni::NewIntArray" => {
                let len = (cpu.x[1] as usize).min(16 * 1024 * 1024);
                self.alloc_int_array(vec![0i32; len])
            }
            "jni::GetIntArrayElements" => {
                let handle = cpu.x[1];
                let is_copy_ptr = cpu.x[2];
                let Some(JniObject::IntArray(v)) = self.objects.get(&handle) else {
                    return Some(0);
                };
                let len = v.len();
                let byte_len = (len * 4).max(4) as u64;
                let va = mem.malloc_simple(byte_len);
                for (i, &val) in v.iter().enumerate() {
                    let _ = mem.write_u32(va + (i * 4) as u64, val as u32);
                }
                if is_copy_ptr != 0 {
                    let _ = mem.write_u8(is_copy_ptr, 0);
                }
                self.int_array_pins.insert(va, (handle, len));
                va
            }
            "jni::ReleaseIntArrayElements" => {
                let elems_va = cpu.x[2];
                let mode = cpu.x[3] as u32;
                if let Some((handle, len)) = self.int_array_pins.remove(&elems_va) {
                    if mode != JNI_ABORT {
                        let mut updated = Vec::with_capacity(len);
                        for i in 0..len {
                            let v = mem.read_u32(elems_va + (i * 4) as u64).unwrap_or(0) as i32;
                            updated.push(v);
                        }
                        if let Some(JniObject::IntArray(dst)) = self.objects.get_mut(&handle) {
                            *dst = updated;
                        }
                    }
                }
                0
            }
            "jni::RegisterNatives" => {
                let cls_handle = cpu.x[1];
                let methods_va = cpu.x[2];
                let nmethods = (cpu.x[3] as usize).min(4096);
                let cls_desc = match self.objects.get(&cls_handle) {
                    Some(JniObject::Class(c)) => c.clone(),
                    _ => return Some((-1i64) as u64),
                };
                for i in 0..nmethods {
                    let entry = methods_va + (i * 24) as u64;
                    let Ok(name_ptr) = mem.read_u64(entry) else {
                        return Some((-1i64) as u64);
                    };
                    let Ok(sig_ptr) = mem.read_u64(entry + 8) else {
                        return Some((-1i64) as u64);
                    };
                    let Ok(fn_ptr) = mem.read_u64(entry + 16) else {
                        return Some((-1i64) as u64);
                    };
                    let name = mem.read_cstr(name_ptr, 256).unwrap_or_default();
                    let sig = mem.read_cstr(sig_ptr, 512).unwrap_or_default();
                    if !name.is_empty() && !sig.is_empty() && fn_ptr != 0 {
                        self.registered_natives
                            .insert((cls_desc.clone(), name, sig), fn_ptr);
                    }
                }
                JNI_OK
            }
            "jni::UnregisterNatives" => {
                let cls_handle = cpu.x[1];
                if let Some(JniObject::Class(c)) = self.objects.get(&cls_handle).cloned() {
                    self.registered_natives.retain(|(k, _, _), _| k != &c);
                }
                JNI_OK
            }
            _ => return None,
        };
        Some(ret)
    }
}
