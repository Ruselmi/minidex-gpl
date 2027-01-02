// SPDX-License-Identifier: GPL-3.0-or-later
//! Optional bridge connecting `minidex-runtime`'s DEX VM to the `minidex-m8`
//! ARM64 Cranelift JIT + ANGLE GLES 3.0 runtime (`--features m8-native`).

use crate::apk::Apk;
use crate::vm::{alloc_obj, Object, Value};

fn make_string_value(s: String) -> Value {
    alloc_obj(Object {
        class: "Ljava/lang/String;".into(),
        string: Some(s),
        ..Default::default()
    })
}
use minidex_m8::jni_bridge::JniObject;
use minidex_m8::M8Runtime;
use std::collections::HashSet;

pub struct M8VmBridge {
    pub rt: M8Runtime,
    assets_loaded: bool,
    loaded_short_names: HashSet<String>,
}

impl M8VmBridge {
    pub fn new(with_angle: bool) -> Result<Self, String> {
        let mut rt = if with_angle && minidex_m8::gpu_hw::AngleProbe::probe().available {
            match M8Runtime::new_with_angle(320, 240) {
                Ok(r) => r,
                Err(_) => M8Runtime::new(None).map_err(|e| e.to_string())?,
            }
        } else {
            M8Runtime::new(None).map_err(|e| e.to_string())?
        };
        rt.install_jni().map_err(|e| e.to_string())?;
        Ok(Self {
            rt,
            assets_loaded: false,
            loaded_short_names: HashSet::new(),
        })
    }

    pub fn loaded_lib_count(&self) -> usize {
        self.rt.loaded_libs.len()
    }

    pub fn angle_draw_calls(&self) -> u64 {
        self.rt.angle_gles.as_ref().map(|a| a.draw_calls).unwrap_or(0)
    }

    pub fn has_arm64_lib(apk: &Apk, short_name: &str) -> bool {
        let entry = format!("lib/arm64-v8a/lib{short_name}.so");
        apk.has_entry(&entry)
    }

    pub fn load_from_apk(&mut self, apk: &Apk, short_name: &str) -> Result<(), String> {
        if !self.assets_loaded {
            for asset in apk.assets() {
                if let Ok(bytes) = apk.read_asset(&asset) {
                    self.rt.hle.assets.insert(asset, bytes);
                }
            }
            self.assets_loaded = true;
        }
        if self.loaded_short_names.contains(short_name) {
            return Ok(());
        }
        let file_name = format!("lib{short_name}.so");
        let entry = format!("lib/arm64-v8a/{file_name}");
        let bytes = apk.read(&entry)?;
        self.rt
            .load_arm64_so(&file_name, &bytes)
            .map_err(|e| e.to_string())?;
        self.loaded_short_names.insert(short_name.to_string());
        Ok(())
    }

    pub fn try_call_native(
        &mut self,
        decl: &str,
        is_static: bool,
        name: &str,
        proto: &str,
        params: &[String],
        ret: &str,
        args: &[Value],
        read_str: &dyn Fn(&Value) -> String,
    ) -> Result<Option<Value>, String> {
        let candidates = crate::jni::jni_symbol_candidates(decl, name, proto);
        let Some(fn_va) = self.rt.lookup_jni_native(decl, name, proto, &candidates) else {
            return Ok(None);
        };

        let thiz = if is_static {
            self.rt.hle.jni.alloc_class(decl)
        } else {
            match args.first() {
                Some(Value::Null) | None => 0,
                Some(_) => self.rt.hle.jni.alloc_object(JniObject::Opaque(1)),
            }
        };

        let param_args: &[Value] = if is_static {
            args
        } else {
            args.get(1..).unwrap_or(&[])
        };

        let mut int_args: Vec<u64> = Vec::new();
        let mut float_args: Vec<f32> = Vec::new();
        for (i, v) in param_args.iter().take(params.len()).enumerate() {
            let p_desc = &params[i];
            match (p_desc.as_str(), v) {
                ("F", Value::Float(f)) => float_args.push(*f),
                ("F", Value::Int(x)) => float_args.push(f32::from_bits(*x as u32)),
                ("Ljava/lang/String;", Value::Null) => int_args.push(0),
                ("Ljava/lang/String;", _) => {
                    let s = read_str(v);
                    int_args.push(self.rt.hle.jni.alloc_string(s));
                }
                ("[I", Value::Object(o)) => {
                    let b = o.borrow();
                    if let Some(elems) = &b.array {
                        let ints: Vec<i32> = elems
                            .iter()
                            .map(|ev| match ev {
                                Value::Int(x) => *x,
                                _ => 0,
                            })
                            .collect();
                        int_args.push(self.rt.hle.jni.alloc_int_array(ints));
                    } else {
                        int_args.push(0);
                    }
                }
                (_, Value::Int(x)) => int_args.push(*x as i64 as u64),
                (_, Value::Long(x)) => int_args.push(*x as u64),
                (_, Value::Float(f)) => int_args.push(f.to_bits() as u64),
                (_, Value::Double(d)) => int_args.push(d.to_bits()),
                (_, Value::Null) => int_args.push(0),
                (_, Value::Object(_)) => {
                    int_args.push(self.rt.hle.jni.alloc_object(JniObject::Opaque(i as u64 + 2)));
                }
            }
        }

        let raw = self
            .rt
            .call_jni_native(fn_va, thiz, &int_args, &float_args)
            .map_err(|e| format!("M8 ARM64 native call {decl}->{name}{proto} failed: {e}"))?;

        let result = match ret {
            "V" => Value::Null,
            "Z" => Value::Int(if raw as u8 != 0 { 1 } else { 0 }),
            "B" | "C" | "S" | "I" => Value::Int(raw as u32 as i32),
            "J" => Value::Long(raw as i64),
            "F" => Value::Float(f32::from_bits(self.rt.cpu.v[0] as u32)),
            "Ljava/lang/String;" => {
                if raw == 0 {
                    Value::Null
                } else {
                    match self.rt.hle.jni.get_object(raw) {
                        Some(JniObject::String(s)) => make_string_value(s.clone()),
                        _ => return Err(format!("M8 JNI {decl}->{name}{proto} returned invalid jstring handle {raw:#x}")),
                    }
                }
            }
            "[I" => {
                if raw == 0 {
                    Value::Null
                } else {
                    match self.rt.hle.jni.get_object(raw) {
                        Some(JniObject::IntArray(v)) => alloc_obj(Object {
                            class: "[I".into(),
                            array: Some(v.iter().map(|&x| Value::Int(x)).collect()),
                            ..Default::default()
                        }),
                        _ => return Err(format!("M8 JNI {decl}->{name}{proto} returned invalid jintArray handle {raw:#x}")),
                    }
                }
            }
            _ => return Err(format!("M8 JNI {decl}->{name}{proto}: unsupported return type {ret}")),
        };
        Ok(Some(result))
    }
}
