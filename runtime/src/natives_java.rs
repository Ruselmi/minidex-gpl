// SPDX-License-Identifier: GPL-3.0-or-later
//! Extra `java.*` native methods. Called from `Vm::try_native` for any
//! unresolved Java method key (`Lclass;->name(proto)ret`).

use crate::vm::{Fault, Object, ReflectFieldMeta, ReflectMethodMeta, Value, Vm, VRes};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const NUMBER_FORMAT: &str = "Ljava/lang/NumberFormatException;";
const STRING_INDEX_OOB: &str = "Ljava/lang/StringIndexOutOfBoundsException;";

thread_local! {
    static RUNTIME_SINGLETON: RefCell<Option<Value>> = RefCell::new(None);
    static CLASSLOADER_SINGLETON: RefCell<Option<Value>> = RefCell::new(None);
}

pub(crate) fn try_native(
    vm: &mut Vm,
    key: &str,
    args: &[Value],
) -> VRes<Option<Option<Value>>> {
    if key == "Ljava/lang/Object;->clone()Ljava/lang/Object;"
        || key.ends_with("->clone()Ljava/lang/Object;")
    {
        return clone_native(args);
    }
    // Arrays inherit Object's methods; their receiver class is the array
    // descriptor (e.g. "[I", "[Ljava/lang/String;") and has no super chain.
    if key.starts_with('[') {
        if let Some(v) = try_array_native(vm, key, args)? {
            return Ok(Some(Some(v)));
        }
    }
    let ret = match key {
        // ---- Integer ----
        "Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I" => {
            let s = match args.first() {
                Some(Value::Object(o)) => o.borrow().string.clone(),
                _ => None,
            };
            let s = match s {
                Some(s) => s,
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            };
            match parse_radix(&s, 10).and_then(|v| i32::try_from(v).ok()) {
                Some(v) => Value::Int(v),
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Integer;->parseInt(Ljava/lang/String;I)I" => {
            let radix = arg_int(args, 1).unwrap_or(10);
            let s = match args.first() {
                Some(Value::Object(o)) => o.borrow().string.clone(),
                _ => None,
            };
            let s = match s {
                Some(s) => s,
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            };
            if !(2..=36).contains(&radix) {
                return Err(vm.make_exception(NUMBER_FORMAT));
            }
            match parse_radix(&s, radix as u32).and_then(|v| i32::try_from(v).ok()) {
                Some(v) => Value::Int(v),
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Integer;->toString(I)Ljava/lang/String;" => {
            let v = arg_int(args, 0).unwrap_or(0);
            vm.make_string(v.to_string())
        }
        "Ljava/lang/Integer;->toHexString(I)Ljava/lang/String;" => {
            let v = arg_int(args, 0).unwrap_or(0) as u32;
            vm.make_string(format!("{v:x}"))
        }
        "Ljava/lang/Integer;->toBinaryString(I)Ljava/lang/String;" => {
            let v = arg_int(args, 0).unwrap_or(0) as u32;
            vm.make_string(format!("{v:b}"))
        }
        "Ljava/lang/Integer;->toOctalString(I)Ljava/lang/String;" => {
            let v = arg_int(args, 0).unwrap_or(0) as u32;
            vm.make_string(format!("{v:o}"))
        }
        "Ljava/lang/Integer;->toString(II)Ljava/lang/String;" => {
            let v = arg_int(args, 0).unwrap_or(0);
            let radix = arg_int(args, 1).unwrap_or(10);
            vm.make_string(int_to_string_radix(v, radix))
        }
        "Ljava/lang/Integer;->max(II)I" => {
            Value::Int(arg_int(args, 0).unwrap_or(0).max(arg_int(args, 1).unwrap_or(0)))
        }
        "Ljava/lang/Integer;->min(II)I" => {
            Value::Int(arg_int(args, 0).unwrap_or(0).min(arg_int(args, 1).unwrap_or(0)))
        }
        "Ljava/lang/Integer;->compare(II)I" => {
            let a = arg_int(args, 0).unwrap_or(0);
            let b = arg_int(args, 1).unwrap_or(0);
            Value::Int(match a.cmp(&b) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            })
        }
        "Ljava/lang/Integer;->bitCount(I)I" => {
            Value::Int((arg_int(args, 0).unwrap_or(0) as u32).count_ones() as i32)
        }
        "Ljava/lang/Integer;->decode(Ljava/lang/String;)Ljava/lang/Integer;" => {
            let s = arg_text(vm, args, 0);
            match decode_int(&s) {
                Some(v) => {
                    let obj = vm.new_object("Ljava/lang/Integer;")?;
                    vm.field_set(&obj, "value", Value::Int(v));
                    obj
                }
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;" => {
            let v = arg_int(args, 0).unwrap_or(0);
            let obj = vm.new_object("Ljava/lang/Integer;")?;
            vm.field_set(&obj, "value", Value::Int(v));
            obj
        }
        "Ljava/lang/Integer;->valueOf(Ljava/lang/String;)Ljava/lang/Integer;" => {
            if is_null_arg(args, 0) {
                return Err(vm.make_exception(NUMBER_FORMAT));
            }
            let s = arg_text(vm, args, 0);
            match parse_radix(&s, 10).and_then(|v| i32::try_from(v).ok()) {
                Some(v) => {
                    let obj = vm.new_object("Ljava/lang/Integer;")?;
                    vm.field_set(&obj, "value", Value::Int(v));
                    obj
                }
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Integer;->valueOf(Ljava/lang/String;I)Ljava/lang/Integer;" => {
            let radix = arg_int(args, 1).unwrap_or(10);
            if is_null_arg(args, 0) || !(2..=36).contains(&radix) {
                return Err(vm.make_exception(NUMBER_FORMAT));
            }
            let s = arg_text(vm, args, 0);
            match parse_radix(&s, radix as u32).and_then(|v| i32::try_from(v).ok()) {
                Some(v) => {
                    let obj = vm.new_object("Ljava/lang/Integer;")?;
                    vm.field_set(&obj, "value", Value::Int(v));
                    obj
                }
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Integer;->toString()Ljava/lang/String;" => {
            vm.make_string(box_i32(args.first()).to_string())
        }
        "Ljava/lang/Integer;->equals(Ljava/lang/Object;)Z" => {
            let same = is_wrapper_arg(args.get(1), "Ljava/lang/Integer;")
                && box_i32(args.first()) == box_i32(args.get(1));
            Value::Int(same as i32)
        }
        "Ljava/lang/Integer;->hashCode()I" => Value::Int(box_i32(args.first())),
        "Ljava/lang/Integer;->compareTo(Ljava/lang/Integer;)I"
        | "Ljava/lang/Integer;->compareTo(Ljava/lang/Object;)I" => {
            require_wrapper_arg(args, 1, "Ljava/lang/Integer;", vm)?;
            Value::Int(compare_i32(box_i32(args.first()), box_i32(args.get(1))))
        }
        "Ljava/lang/Integer;->intValue()I" => Value::Int(match args.first() {
            Some(Value::Int(i)) => *i,
            Some(Value::Long(l)) => *l as i32,
            Some(other) => vm
                .get_object_field(other, "value")
                .and_then(|v| vm.int_of(&v))
                .unwrap_or(0),
            None => 0,
        }),

        // ---- Long ----
        "Ljava/lang/Long;->parseLong(Ljava/lang/String;)J" => {
            let s = match args.first() {
                Some(Value::Object(o)) => o.borrow().string.clone(),
                _ => None,
            };
            let s = match s {
                Some(s) => s,
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            };
            match parse_radix(&s, 10) {
                Some(v) => Value::Long(v),
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Long;->toString(J)Ljava/lang/String;" => {
            let v = arg_long(args, 0).unwrap_or(0);
            vm.make_string(v.to_string())
        }
        "Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;" => {
            let v = arg_long(args, 0).unwrap_or(0);
            let obj = vm.new_object("Ljava/lang/Long;")?;
            vm.field_set(&obj, "value", Value::Long(v));
            obj
        }
        "Ljava/lang/Long;->longValue()J" => Value::Long(match args.first() {
            Some(Value::Long(l)) => *l,
            Some(Value::Int(i)) => *i as i64,
            Some(other) => match vm.get_object_field(other, "value") {
                Some(Value::Long(l)) => l,
                Some(Value::Int(i)) => i as i64,
                _ => 0,
            },
            None => 0,
        }),
        "Ljava/lang/Long;->parseLong(Ljava/lang/String;I)J" => {
            let radix = arg_int(args, 1).unwrap_or(10);
            if is_null_arg(args, 0) || !(2..=36).contains(&radix) {
                return Err(vm.make_exception(NUMBER_FORMAT));
            }
            let s = arg_text(vm, args, 0);
            match parse_radix(&s, radix as u32) {
                Some(v) => Value::Long(v),
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Long;->valueOf(Ljava/lang/String;)Ljava/lang/Long;" => {
            if is_null_arg(args, 0) {
                return Err(vm.make_exception(NUMBER_FORMAT));
            }
            let s = arg_text(vm, args, 0);
            match parse_radix(&s, 10) {
                Some(v) => {
                    let obj = vm.new_object("Ljava/lang/Long;")?;
                    vm.field_set(&obj, "value", Value::Long(v));
                    obj
                }
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Long;->valueOf(Ljava/lang/String;I)Ljava/lang/Long;" => {
            let radix = arg_int(args, 1).unwrap_or(10);
            if is_null_arg(args, 0) || !(2..=36).contains(&radix) {
                return Err(vm.make_exception(NUMBER_FORMAT));
            }
            let s = arg_text(vm, args, 0);
            match parse_radix(&s, radix as u32) {
                Some(v) => {
                    let obj = vm.new_object("Ljava/lang/Long;")?;
                    vm.field_set(&obj, "value", Value::Long(v));
                    obj
                }
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Long;->toString()Ljava/lang/String;" => {
            vm.make_string(box_i64(args.first()).to_string())
        }
        "Ljava/lang/Long;->equals(Ljava/lang/Object;)Z" => {
            let same = is_wrapper_arg(args.get(1), "Ljava/lang/Long;")
                && box_i64(args.first()) == box_i64(args.get(1));
            Value::Int(same as i32)
        }
        "Ljava/lang/Long;->hashCode()I" => {
            let v = box_i64(args.first());
            Value::Int((v ^ ((v as u64) >> 32) as i64) as i32)
        }
        "Ljava/lang/Long;->compareTo(Ljava/lang/Long;)I"
        | "Ljava/lang/Long;->compareTo(Ljava/lang/Object;)I" => {
            require_wrapper_arg(args, 1, "Ljava/lang/Long;", vm)?;
            Value::Int(match box_i64(args.first()).cmp(&box_i64(args.get(1))) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            })
        }

        // ---- Float / Double wrappers ----
        "Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;" => {
            let v = arg_double(args, 0).unwrap_or(0.0);
            let obj = vm.new_object("Ljava/lang/Double;")?;
            vm.field_set(&obj, "value", Value::Double(v));
            obj
        }
        "Ljava/lang/Double;->doubleValue()D" => match unbox(args.first()) {
            Value::Double(d) => Value::Double(d),
            Value::Float(f) => Value::Double(f as f64),
            Value::Int(i) => Value::Double(i as f64),
            Value::Long(l) => Value::Double(l as f64),
            _ => Value::Double(0.0),
        },
        "Ljava/lang/Float;->valueOf(F)Ljava/lang/Float;" => {
            let v = arg_float(args, 0).unwrap_or(0.0);
            let obj = vm.new_object("Ljava/lang/Float;")?;
            vm.field_set(&obj, "value", Value::Float(v));
            obj
        }
        "Ljava/lang/Float;->floatValue()F" => match unbox(args.first()) {
            Value::Float(f) => Value::Float(f),
            Value::Double(d) => Value::Float(d as f32),
            Value::Int(i) => Value::Float(i as f32),
            Value::Long(l) => Value::Float(l as f32),
            _ => Value::Float(0.0),
        },
        "Ljava/lang/Float;->valueOf(Ljava/lang/String;)Ljava/lang/Float;" => {
            if is_null_arg(args, 0) {
                return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
            }
            let s = arg_text(vm, args, 0);
            match parse_java_f32(&s) {
                Some(v) => {
                    let obj = vm.new_object("Ljava/lang/Float;")?;
                    vm.field_set(&obj, "value", Value::Float(v));
                    obj
                }
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Float;->toString()Ljava/lang/String;" => {
            vm.make_string(float_to_java_string_f32(box_f32(args.first())))
        }
        "Ljava/lang/Float;->toString(F)Ljava/lang/String;" => {
            vm.make_string(float_to_java_string_f32(arg_float(args, 0).unwrap_or(0.0)))
        }
        "Ljava/lang/Float;->equals(Ljava/lang/Object;)Z" => {
            let same = is_wrapper_arg(args.get(1), "Ljava/lang/Float;")
                && f32_bits(box_f32(args.first())) == f32_bits(box_f32(args.get(1)));
            Value::Int(same as i32)
        }
        "Ljava/lang/Float;->hashCode()I" => Value::Int(f32_bits(box_f32(args.first())) as i32),
        "Ljava/lang/Float;->compareTo(Ljava/lang/Float;)I"
        | "Ljava/lang/Float;->compareTo(Ljava/lang/Object;)I" => {
            require_wrapper_arg(args, 1, "Ljava/lang/Float;", vm)?;
            Value::Int(compare_f32(box_f32(args.first()), box_f32(args.get(1))))
        }
        "Ljava/lang/Float;->isNaN(F)Z" => {
            Value::Int(arg_float(args, 0).map(|f| f.is_nan()).unwrap_or(false) as i32)
        }
        "Ljava/lang/Float;->isInfinite(F)Z" => {
            Value::Int(arg_float(args, 0).map(|f| f.is_infinite()).unwrap_or(false) as i32)
        }
        "Ljava/lang/Float;->isNaN()Z" => Value::Int(box_f32(args.first()).is_nan() as i32),
        "Ljava/lang/Float;->isInfinite()Z" => Value::Int(box_f32(args.first()).is_infinite() as i32),
        "Ljava/lang/Float;->compare(FF)I" => {
            let (a, b) = two_floats(args);
            Value::Int(compare_f32(a, b))
        }
        "Ljava/lang/Float;->parseFloat(Ljava/lang/String;)F" => {
            if is_null_arg(args, 0) {
                return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
            }
            let s = arg_text(vm, args, 0);
            match parse_java_f32(&s) {
                Some(v) => Value::Float(v),
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Float;->floatToIntBits(F)I" => {
            let f = arg_float(args, 0).unwrap_or(0.0);
            Value::Int(f32_bits(f) as i32)
        }
        "Ljava/lang/Float;->floatToRawIntBits(F)I" => {
            let f = arg_float(args, 0).unwrap_or(0.0);
            Value::Int(f.to_bits() as i32)
        }
        "Ljava/lang/Float;->intBitsToFloat(I)F" => {
            let bits = arg_int(args, 0).unwrap_or(0) as u32;
            Value::Float(f32::from_bits(bits))
        }
        "Ljava/lang/Double;->valueOf(Ljava/lang/String;)Ljava/lang/Double;" => {
            if is_null_arg(args, 0) {
                return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
            }
            let s = arg_text(vm, args, 0);
            match parse_java_f64(&s) {
                Some(v) => {
                    let obj = vm.new_object("Ljava/lang/Double;")?;
                    vm.field_set(&obj, "value", Value::Double(v));
                    obj
                }
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Double;->toString()Ljava/lang/String;" => {
            vm.make_string(float_to_java_string(box_f64(args.first())))
        }
        "Ljava/lang/Double;->toString(D)Ljava/lang/String;" => {
            vm.make_string(float_to_java_string(arg_double(args, 0).unwrap_or(0.0)))
        }
        "Ljava/lang/Double;->equals(Ljava/lang/Object;)Z" => {
            let same = is_wrapper_arg(args.get(1), "Ljava/lang/Double;")
                && f64_bits(box_f64(args.first())) == f64_bits(box_f64(args.get(1)));
            Value::Int(same as i32)
        }
        "Ljava/lang/Double;->hashCode()I" => {
            let b = f64_bits(box_f64(args.first()));
            Value::Int((b as u64 ^ (b as u64) >> 32) as i32)
        }
        "Ljava/lang/Double;->compareTo(Ljava/lang/Double;)I"
        | "Ljava/lang/Double;->compareTo(Ljava/lang/Object;)I" => {
            require_wrapper_arg(args, 1, "Ljava/lang/Double;", vm)?;
            Value::Int(compare_f64(box_f64(args.first()), box_f64(args.get(1))))
        }
        "Ljava/lang/Double;->isNaN(D)Z" => {
            Value::Int(arg_double(args, 0).map(|d| d.is_nan()).unwrap_or(false) as i32)
        }
        "Ljava/lang/Double;->isInfinite(D)Z" => {
            Value::Int(arg_double(args, 0).map(|d| d.is_infinite()).unwrap_or(false) as i32)
        }
        "Ljava/lang/Double;->isNaN()Z" => Value::Int(box_f64(args.first()).is_nan() as i32),
        "Ljava/lang/Double;->isInfinite()Z" => {
            Value::Int(box_f64(args.first()).is_infinite() as i32)
        }
        "Ljava/lang/Double;->compare(DD)I" => {
            let (a, b) = two_doubles(args);
            Value::Int(compare_f64(a, b))
        }
        "Ljava/lang/Double;->parseDouble(Ljava/lang/String;)D" => {
            if is_null_arg(args, 0) {
                return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
            }
            let s = arg_text(vm, args, 0);
            match parse_java_f64(&s) {
                Some(v) => Value::Double(v),
                None => return Err(vm.make_exception(NUMBER_FORMAT)),
            }
        }
        "Ljava/lang/Double;->doubleToLongBits(D)J" => {
            let d = arg_double(args, 0).unwrap_or(0.0);
            Value::Long(f64_bits(d) as i64)
        }
        "Ljava/lang/Double;->doubleToRawLongBits(D)J" => {
            let d = arg_double(args, 0).unwrap_or(0.0);
            Value::Long(d.to_bits() as i64)
        }
        "Ljava/lang/Double;->longBitsToDouble(J)D" => {
            let bits = arg_long(args, 0).unwrap_or(0) as u64;
            Value::Double(f64::from_bits(bits))
        }

        // ---- Number ----
        "Ljava/lang/Number;->intValue()I" => Value::Int(box_i32(args.first())),
        "Ljava/lang/Number;->longValue()J" => Value::Long(box_i64(args.first())),
        "Ljava/lang/Number;->floatValue()F" => Value::Float(box_f32(args.first())),
        "Ljava/lang/Number;->doubleValue()D" => Value::Double(box_f64(args.first())),

        // ---- Math ----
        "Ljava/lang/Math;->IEEEremainder(DD)D" => {
            let (x, y) = two_doubles(args);
            if x.is_nan() || y.is_nan() || x.is_infinite() || y == 0.0 {
                Value::Double(f64::NAN)
            } else if y.is_infinite() {
                Value::Double(x)
            } else {
                let q = x / y;
                let r = java_rint(q);
                let r = x - r * y;
                Value::Double(r)
            }
        }
        "Ljava/lang/Math;->abs(I)I" => Value::Int(arg_int(args, 0).unwrap_or(0).wrapping_abs()),
        "Ljava/lang/Math;->abs(J)J" => Value::Long(arg_long(args, 0).unwrap_or(0).wrapping_abs()),
        "Ljava/lang/Math;->abs(F)F" => Value::Float(arg_float(args, 0).unwrap_or(0.0).abs()),
        "Ljava/lang/Math;->abs(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).abs()),
        "Ljava/lang/Math;->min(II)I" => {
            Value::Int(arg_int(args, 0).unwrap_or(0).min(arg_int(args, 1).unwrap_or(0)))
        }
        "Ljava/lang/Math;->max(II)I" => {
            Value::Int(arg_int(args, 0).unwrap_or(0).max(arg_int(args, 1).unwrap_or(0)))
        }
        "Ljava/lang/Math;->min(JJ)J" => {
            let (a, b) = two_longs(args);
            Value::Long(a.min(b))
        }
        "Ljava/lang/Math;->max(JJ)J" => {
            let (a, b) = two_longs(args);
            Value::Long(a.max(b))
        }
        "Ljava/lang/Math;->sqrt(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).sqrt()),
        "Ljava/lang/Math;->round(D)J" => Value::Long(java_round_d(arg_double(args, 0).unwrap_or(0.0))),
        "Ljava/lang/Math;->round(F)I" => Value::Int(java_round_f(arg_float(args, 0).unwrap_or(0.0))),
        "Ljava/lang/Math;->floor(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).floor()),
        "Ljava/lang/Math;->ceil(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).ceil()),
        "Ljava/lang/Math;->atan2(DD)D" => {
            let (y, x) = two_doubles(args);
            Value::Double(y.atan2(x))
        }
        "Ljava/lang/Math;->pow(DD)D" => {
            let (a, b) = two_doubles(args);
            Value::Double(a.powf(b))
        }
        "Ljava/lang/Math;->min(DD)D" => {
            let (a, b) = two_doubles(args);
            Value::Double(java_min_d(a, b))
        }
        "Ljava/lang/Math;->max(DD)D" => {
            let (a, b) = two_doubles(args);
            Value::Double(java_max_d(a, b))
        }
        "Ljava/lang/Math;->min(FF)F" => {
            let (a, b) = two_floats(args);
            Value::Float(java_min_f(a, b))
        }
        "Ljava/lang/Math;->max(FF)F" => {
            let (a, b) = two_floats(args);
            Value::Float(java_max_f(a, b))
        }
        "Ljava/lang/Math;->floorMod(II)I" => {
            let (x, y) = (arg_int(args, 0).unwrap_or(0), arg_int(args, 1).unwrap_or(0));
            if y == 0 {
                return Err(vm.make_exception("Ljava/lang/ArithmeticException;"));
            }
            Value::Int(floor_mod_i32(x, y))
        }
        "Ljava/lang/Math;->floorMod(JJ)J" => {
            let (x, y) = two_longs(args);
            if y == 0 {
                return Err(vm.make_exception("Ljava/lang/ArithmeticException;"));
            }
            Value::Long(floor_mod_i64(x, y))
        }
        "Ljava/lang/Math;->floorDiv(II)I" => {
            let (x, y) = (arg_int(args, 0).unwrap_or(0), arg_int(args, 1).unwrap_or(0));
            if y == 0 {
                return Err(vm.make_exception("Ljava/lang/ArithmeticException;"));
            }
            Value::Int(floor_div_i32(x, y))
        }
        "Ljava/lang/Math;->floorDiv(JJ)J" => {
            let (x, y) = two_longs(args);
            if y == 0 {
                return Err(vm.make_exception("Ljava/lang/ArithmeticException;"));
            }
            Value::Long(floor_div_i64(x, y))
        }
        "Ljava/lang/Math;->signum(D)D" => {
            let d = arg_double(args, 0).unwrap_or(0.0);
            Value::Double(if d.is_nan() {
                f64::NAN
            } else if d > 0.0 {
                1.0
            } else if d < 0.0 {
                -1.0
            } else {
                d
            })
        }
        "Ljava/lang/Math;->signum(F)F" => {
            let f = arg_float(args, 0).unwrap_or(0.0);
            Value::Float(if f.is_nan() {
                f32::NAN
            } else if f > 0.0 {
                1.0
            } else if f < 0.0 {
                -1.0
            } else {
                f
            })
        }
        "Ljava/lang/Math;->exp(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).exp()),
        "Ljava/lang/Math;->log(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).ln()),
        "Ljava/lang/Math;->log10(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).log10()),
        "Ljava/lang/Math;->sin(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).sin()),
        "Ljava/lang/Math;->cos(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).cos()),
        "Ljava/lang/Math;->tan(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).tan()),
        "Ljava/lang/Math;->asin(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).asin()),
        "Ljava/lang/Math;->acos(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).acos()),
        "Ljava/lang/Math;->atan(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).atan()),
        "Ljava/lang/Math;->cbrt(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).cbrt()),
        "Ljava/lang/Math;->sinh(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).sinh()),
        "Ljava/lang/Math;->cosh(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).cosh()),
        "Ljava/lang/Math;->tanh(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).tanh()),
        "Ljava/lang/Math;->hypot(DD)D" => {
            let (a, b) = two_doubles(args);
            Value::Double(a.hypot(b))
        }
        "Ljava/lang/Math;->toRadians(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).to_radians()),
        "Ljava/lang/Math;->toDegrees(D)D" => Value::Double(arg_double(args, 0).unwrap_or(0.0).to_degrees()),
        "Ljava/lang/Math;->copySign(DD)D" => {
            let (mag, sign) = two_doubles(args);
            Value::Double(mag.copysign(sign))
        }
        "Ljava/lang/Math;->copySign(FF)F" => {
            let (mag, sign) = two_floats(args);
            Value::Float(mag.copysign(sign))
        }
        "Ljava/lang/Math;->rint(D)D" => Value::Double(java_rint(arg_double(args, 0).unwrap_or(0.0))),
        "Ljava/lang/Math;->random()D" => {
            use std::sync::atomic::{AtomicU64, Ordering};
            static SEED: OnceLock<AtomicU64> = OnceLock::new();
            let cell = SEED.get_or_init(|| {
                AtomicU64::new(
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_nanos() as u64)
                        .unwrap_or(0x9E3779B97F4A7C15)
                        | 1,
                )
            });
            let mut z = cell
                .fetch_add(0x9E3779B97F4A7C15, Ordering::Relaxed)
                .wrapping_add(0x9E3779B97F4A7C15);
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
            z ^= z >> 31;
            Value::Double((z >> 11) as f64 / (1u64 << 53) as f64)
        }

        // ---- System ----
        "Ljava/lang/System;->nanoTime()J" => {
            static START: OnceLock<Instant> = OnceLock::new();
            let start = START.get_or_init(Instant::now);
            Value::Long(start.elapsed().as_nanos() as i64)
        }
        "Ljava/lang/System;->currentTimeMillis()J" => {
            let ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            Value::Long(ms)
        }

        // ---- System bootstrap ----
        "Ljava/lang/System;->loadLibrary(Ljava/lang/String;)V" => {
            if is_null_arg(args, 0) {
                return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
            }
            let name = arg_text(vm, args, 0);
            if vm.apk().is_some() {
                let entry = if name.is_empty()
                    || name.contains('/')
                    || name.contains('\\')
                    || name.contains('\0')
                {
                    None
                } else {
                    let file = format!("lib{name}.so");
                    vm.apk()
                        .and_then(|apk| {
                            apk.native_libs()
                                .into_iter()
                                .find(|(_, path)| path.rsplit('/').next() == Some(file.as_str()))
                        })
                        .map(|_| name.clone())
                };
                match entry {
                    Some(lib) => crate::jni::record_loaded_lib(&lib),
                    None => {
                        return Err(native_exception(
                            vm,
                            "Ljava/lang/UnsatisfiedLinkError;",
                            &format!(
                                "no lib{name}.so for this APK in lib/<abi>/ (System.loadLibrary({name}))"
                            ),
                        ));
                    }
                }
            }
            Value::Null
        }
        "Ljava/lang/System;->load(Ljava/lang/String;)V" => {
            if is_null_arg(args, 0) {
                return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
            }
            let path = arg_text(vm, args, 0);
            if vm.apk().is_some() {
                if path.is_empty() || !std::path::Path::new(&path).is_file() {
                    return Err(native_exception(
                        vm,
                        "Ljava/lang/UnsatisfiedLinkError;",
                        &format!("library not found: {path}"),
                    ));
                }
                crate::jni::record_loaded_lib(&path);
            }
            Value::Null
        }
        "Ljava/lang/System;->gc()V" => Value::Null,
        "Ljava/lang/System;->getProperty(Ljava/lang/String;)Ljava/lang/String;" => {
            if is_null_arg(args, 0) {
                return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
            }
            let key = arg_text(vm, args, 0);
            match system_property(&key) {
                Some(v) => vm.make_string(v),
                None => Value::Null,
            }
        }
        "Ljava/lang/System;->getProperty(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;" => {
            if is_null_arg(args, 0) {
                return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
            }
            let key = arg_text(vm, args, 0);
            match system_property(&key) {
                Some(v) => vm.make_string(v),
                None => args.get(1).cloned().unwrap_or(Value::Null),
            }
        }
        "Ljava/lang/System;->getenv(Ljava/lang/String;)Ljava/lang/String;" => {
            if is_null_arg(args, 0) {
                return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
            }
            let key = arg_text(vm, args, 0);
            match std::env::var(&key) {
                Ok(v) => vm.make_string(v),
                Err(_) => Value::Null,
            }
        }
        "Ljava/lang/System;->lineSeparator()Ljava/lang/String;" => vm.make_string("\n".to_string()),
        "Ljava/lang/System;->identityHashCode(Ljava/lang/Object;)I" => match args.first() {
            Some(Value::Object(o)) => Value::Int(identity_hash(Rc::as_ptr(o) as usize)),
            _ => Value::Int(0),
        },

        // ---- Runtime ----
        "Ljava/lang/Runtime;->getRuntime()Ljava/lang/Runtime;" => {
            shared_object(&RUNTIME_SINGLETON, "Ljava/lang/Runtime;")
        }
        "Ljava/lang/Runtime;->availableProcessors()I" => {
            let n = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1);
            Value::Int(n.min(i32::MAX as usize) as i32)
        }
        "Ljava/lang/Runtime;->maxMemory()J" => Value::Long(512 * 1024 * 1024),
        "Ljava/lang/Runtime;->totalMemory()J" => Value::Long(64 * 1024 * 1024),
        "Ljava/lang/Runtime;->freeMemory()J" => Value::Long(32 * 1024 * 1024),
        "Ljava/lang/Runtime;->gc()V" => Value::Null,

        // ---- ClassLoader ----
        "Ljava/lang/ClassLoader;->getSystemClassLoader()Ljava/lang/ClassLoader;" => {
            shared_object(&CLASSLOADER_SINGLETON, "Ljava/lang/ClassLoader;")
        }
        "Ljava/lang/ClassLoader;->getResourceAsStream(Ljava/lang/String;)Ljava/io/InputStream;" => {
            Value::Null
        }
        "Ljava/lang/ClassLoader;->loadClass(Ljava/lang/String;)Ljava/lang/Class;"
        | "Ljava/lang/ClassLoader;->loadClass(Ljava/lang/String;Z)Ljava/lang/Class;" => {
            if is_null_arg(args, 1) {
                return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
            }
            let name = arg_text(vm, args, 1);
            let desc = for_name_desc(&name);
            if !vm.reflect_class_exists(&desc) {
                return Err(vm.make_exception("Ljava/lang/ClassNotFoundException;"));
            }
            reflect_class_value(&desc)
        }
        "Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;" => {
            class_desc_arg(args)?;
            shared_object(&CLASSLOADER_SINGLETON, "Ljava/lang/ClassLoader;")
        }

        // ---- Thread identity ----
        "Ljava/lang/Thread;->getId()J" => match args.first() {
            Some(Value::Object(o)) => {
                if let Some(v) = o.borrow().fields.get("id") {
                    match v {
                        Value::Long(l) => Value::Long(*l),
                        Value::Int(i) => Value::Long(*i as i64),
                        _ => Value::Long(1),
                    }
                } else {
                    let id = (identity_hash(Rc::as_ptr(o) as usize) as i64 & 0x7fff_ffff).max(1);
                    Value::Long(id)
                }
            }
            _ => Value::Long(1),
        },

        // ---- Boolean ----
        "Ljava/lang/Boolean;->parseBoolean(Ljava/lang/String;)Z" => {
            let s = arg_text(vm, args, 0);
            Value::Int(s.eq_ignore_ascii_case("true") as i32)
        }
        "Ljava/lang/Boolean;->toString(Z)Ljava/lang/String;" => {
            let z = arg_int(args, 0).unwrap_or(0) != 0;
            vm.make_string((if z { "true" } else { "false" }).to_string())
        }
        "Ljava/lang/Boolean;->valueOf(Ljava/lang/String;)Ljava/lang/Boolean;" => {
            let s = arg_text(vm, args, 0);
            let z = s.eq_ignore_ascii_case("true") as i32;
            let obj = vm.new_object("Ljava/lang/Boolean;")?;
            vm.field_set(&obj, "value", Value::Int(z));
            obj
        }
        "Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;" => {
            let z = arg_int(args, 0).unwrap_or(0) != 0;
            let obj = vm.new_object("Ljava/lang/Boolean;")?;
            vm.field_set(&obj, "value", Value::Int(z as i32));
            obj
        }
        "Ljava/lang/Boolean;->booleanValue()Z" => Value::Int(match unbox(args.first()) {
            Value::Int(i) => i != 0,
            _ => false,
        } as i32),
        "Ljava/lang/Boolean;->toString()Ljava/lang/String;" => {
            let z = box_i32(args.first()) != 0;
            vm.make_string((if z { "true" } else { "false" }).to_string())
        }
        "Ljava/lang/Boolean;->equals(Ljava/lang/Object;)Z" => {
            let same = is_wrapper_arg(args.get(1), "Ljava/lang/Boolean;")
                && (box_i32(args.first()) != 0) == (box_i32(args.get(1)) != 0);
            Value::Int(same as i32)
        }
        "Ljava/lang/Boolean;->hashCode()I" => {
            Value::Int(if box_i32(args.first()) != 0 { 1231 } else { 1237 })
        }
        "Ljava/lang/Boolean;->compareTo(Ljava/lang/Boolean;)I"
        | "Ljava/lang/Boolean;->compareTo(Ljava/lang/Object;)I" => {
            require_wrapper_arg(args, 1, "Ljava/lang/Boolean;", vm)?;
            Value::Int(compare_i32(
                (box_i32(args.first()) != 0) as i32,
                (box_i32(args.get(1)) != 0) as i32,
            ))
        }

        // ---- Character ----
        "Ljava/lang/Character;->isDigit(C)Z" => {
            let c = arg_int(args, 0).unwrap_or(0);
            Value::Int(is_digit_code(c) as i32)
        }
        "Ljava/lang/Character;->isLetter(C)Z" => {
            let c = arg_int(args, 0).unwrap_or(0);
            let yes = u32::try_from(c)
                .ok()
                .and_then(char::from_u32)
                .map(|ch| ch.is_alphabetic())
                .unwrap_or(false);
            Value::Int(yes as i32)
        }
        "Ljava/lang/Character;->isLetterOrDigit(C)Z" => {
            let c = arg_int(args, 0).unwrap_or(0);
            let yes = u32::try_from(c)
                .ok()
                .and_then(char::from_u32)
                .map(|ch| ch.is_alphanumeric())
                .unwrap_or(false);
            Value::Int(yes as i32)
        }
        "Ljava/lang/Character;->isUpperCase(C)Z" => {
            let c = arg_int(args, 0).unwrap_or(0);
            let yes = u32::try_from(c)
                .ok()
                .and_then(char::from_u32)
                .map(|ch| ch.is_uppercase())
                .unwrap_or(false);
            Value::Int(yes as i32)
        }
        "Ljava/lang/Character;->isLowerCase(C)Z" => {
            let c = arg_int(args, 0).unwrap_or(0);
            let yes = u32::try_from(c)
                .ok()
                .and_then(char::from_u32)
                .map(|ch| ch.is_lowercase())
                .unwrap_or(false);
            Value::Int(yes as i32)
        }
        "Ljava/lang/Character;->isWhitespace(C)Z" => {
            Value::Int(char_is_whitespace(arg_int(args, 0).unwrap_or(0)) as i32)
        }
        "Ljava/lang/Character;->isSpaceChar(C)Z" => {
            let yes = match u32::try_from(arg_int(args, 0).unwrap_or(0)) {
                Ok(u) => matches!(u, 0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028
                    | 0x2029 | 0x202F | 0x205F | 0x3000),
                Err(_) => false,
            };
            Value::Int(yes as i32)
        }
        "Ljava/lang/Character;->getNumericValue(C)I" => {
            Value::Int(char_numeric_value(arg_int(args, 0).unwrap_or(0)))
        }
        "Ljava/lang/Character;->isAlphabetic(I)Z" => {
            let c = arg_int(args, 0).unwrap_or(0);
            let yes = u32::try_from(c)
                .ok()
                .and_then(char::from_u32)
                .map(|ch| ch.is_alphabetic())
                .unwrap_or(false);
            Value::Int(yes as i32)
        }
        "Ljava/lang/Character;->digit(CI)I" => {
            let c = arg_int(args, 0).unwrap_or(0);
            let radix = arg_int(args, 1).unwrap_or(10);
            let d = if (2..=36).contains(&radix) {
                u32::try_from(c)
                    .ok()
                    .and_then(char::from_u32)
                    .and_then(|ch| char_digit(ch, radix as u32))
                    .map(|d| d as i32)
                    .unwrap_or(-1)
            } else {
                -1
            };
            Value::Int(d)
        }
        "Ljava/lang/Character;->toUpperCase(C)C" => {
            let c = arg_int(args, 0).unwrap_or(0) as u16;
            Value::Int(ascii_simple_case(c as u32, true))
        }
        "Ljava/lang/Character;->toLowerCase(C)C" => {
            let c = arg_int(args, 0).unwrap_or(0) as u16;
            Value::Int(ascii_simple_case(c as u32, false))
        }
        "Ljava/lang/Character;->toString(C)Ljava/lang/String;" => {
            let c = arg_int(args, 0).unwrap_or(0) as u16;
            vm.make_string(String::from_utf16_lossy(&[c]))
        }
        "Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;" => {
            let c = arg_int(args, 0).unwrap_or(0);
            let obj = vm.new_object("Ljava/lang/Character;")?;
            vm.field_set(&obj, "value", Value::Int(c));
            obj
        }
        "Ljava/lang/Character;->charValue()C" => match unbox(args.first()) {
            Value::Int(i) => Value::Int(i),
            _ => Value::Int(0),
        },

        // ---- String.format / PrintStream.printf ----
        "Ljava/lang/String;->format(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;" => {
            let fmt = arg_text(vm, args, 0);
            let vals = format_arg_array(args, 1);
            let out = java_format(vm, &fmt, &vals)?;
            vm.make_string(out)
        }
        "Ljava/lang/String;->format(Ljava/util/Locale;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;" => {
            let fmt = arg_text(vm, args, 1);
            let vals = format_arg_array(args, 2);
            let out = java_format(vm, &fmt, &vals)?;
            vm.make_string(out)
        }
        "Ljava/io/PrintStream;->printf(Ljava/lang/String;[Ljava/lang/Object;)Ljava/io/PrintStream;" => {
            let fmt = arg_text(vm, args, 1);
            let vals = format_arg_array(args, 2);
            let text = java_format(vm, &fmt, &vals)?;
            let receiver = args.first().cloned().unwrap_or(Value::Null);
            let text_val = vm.make_string(text);
            vm.call_method(
                "Ljava/io/PrintStream;",
                "print",
                "(Ljava/lang/String;)V",
                &[receiver.clone(), text_val],
            )?;
            receiver
        }
        "Ljava/io/PrintStream;->printf(Ljava/util/Locale;Ljava/lang/String;[Ljava/lang/Object;)Ljava/io/PrintStream;" => {
            let fmt = arg_text(vm, args, 2);
            let vals = format_arg_array(args, 3);
            let text = java_format(vm, &fmt, &vals)?;
            let receiver = args.first().cloned().unwrap_or(Value::Null);
            let text_val = vm.make_string(text);
            vm.call_method(
                "Ljava/io/PrintStream;",
                "print",
                "(Ljava/lang/String;)V",
                &[receiver.clone(), text_val],
            )?;
            receiver
        }

        // ---- String ----
        "Ljava/lang/String;->valueOf(Z)Ljava/lang/String;" => {
            let z = arg_int(args, 0).unwrap_or(0) != 0;
            vm.make_string((if z { "true" } else { "false" }).to_string())
        }
        "Ljava/lang/String;->valueOf(F)Ljava/lang/String;" => {
            let f = arg_float(args, 0).unwrap_or(0.0);
            vm.make_string(float_to_java_string_f32(f))
        }
        "Ljava/lang/String;->valueOf(D)Ljava/lang/String;" => {
            let d = arg_double(args, 0).unwrap_or(0.0);
            vm.make_string(float_to_java_string(d))
        }
        "Ljava/lang/String;->valueOf(C)Ljava/lang/String;" => {
            let c = arg_int(args, 0).unwrap_or(0) as u16;
            vm.make_string(String::from_utf16_lossy(&[c]))
        }
        "Ljava/lang/String;->valueOf([C)Ljava/lang/String;" => {
            let units = arg_char_array(args, 0)?;
            vm.make_string(String::from_utf16_lossy(&units))
        }
        "Ljava/lang/String;->valueOf([CII)Ljava/lang/String;" => {
            let units = arg_char_array(args, 0)?;
            let off = arg_int(args, 1).unwrap_or(0);
            let count = arg_int(args, 2).unwrap_or(0);
            if off < 0 || count < 0 || (off as i64 + count as i64) > units.len() as i64 {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            let start = off as usize;
            vm.make_string(String::from_utf16_lossy(&units[start..start + count as usize]))
        }
        "Ljava/lang/String;-><init>([C)V" => {
            let units = arg_char_array(args, 1)?;
            let text = String::from_utf16_lossy(&units);
            if let Some(Value::Object(o)) = args.first() {
                o.borrow_mut().string = Some(text);
            }
            return Ok(Some(None));
        }
        "Ljava/lang/String;-><init>([CII)V" => {
            let units = arg_char_array(args, 1)?;
            let off = arg_int(args, 2).unwrap_or(0);
            let count = arg_int(args, 3).unwrap_or(0);
            if off < 0 || count < 0 || (off as i64 + count as i64) > units.len() as i64 {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            let start = off as usize;
            let text = String::from_utf16_lossy(&units[start..start + count as usize]);
            if let Some(Value::Object(o)) = args.first() {
                o.borrow_mut().string = Some(text);
            }
            return Ok(Some(None));
        }
        "Ljava/lang/String;->trim()Ljava/lang/String;" => {
            let s = arg_text(vm, args, 0);
            let t = s.trim_matches(|c: char| (c as u32) <= 0x20);
            vm.make_string(t.to_string())
        }
        "Ljava/lang/String;->toUpperCase()Ljava/lang/String;" => {
            let s = arg_text(vm, args, 0);
            vm.make_string(s.to_uppercase())
        }
        "Ljava/lang/String;->toLowerCase()Ljava/lang/String;" => {
            let s = arg_text(vm, args, 0);
            vm.make_string(s.to_lowercase())
        }
        "Ljava/lang/String;->replace(CC)Ljava/lang/String;" => {
            let s = arg_text(vm, args, 0);
            let old = arg_int(args, 1).unwrap_or(0) as u16;
            let new = arg_int(args, 2).unwrap_or(0) as u16;
            let units: Vec<u16> = s
                .encode_utf16()
                .map(|u| if u == old { new } else { u })
                .collect();
            vm.make_string(String::from_utf16_lossy(&units))
        }
        "Ljava/lang/String;->endsWith(Ljava/lang/String;)Z" => {
            let s = arg_text(vm, args, 0);
            let suffix = arg_text(vm, args, 1);
            Value::Int(s.ends_with(&suffix) as i32)
        }
        "Ljava/lang/String;->indexOf(I)I" => {
            let s = arg_text(vm, args, 0);
            let ch = arg_int(args, 1).unwrap_or(-1);
            let idx = find_unit(&s.encode_utf16().collect::<Vec<u16>>(), &unit_needle(ch), 0);
            Value::Int(idx.map(|i| i as i32).unwrap_or(-1))
        }
        "Ljava/lang/String;->lastIndexOf(I)I" => {
            let s = arg_text(vm, args, 0);
            let ch = arg_int(args, 1).unwrap_or(-1);
            let units: Vec<u16> = s.encode_utf16().collect();
            let needle = unit_needle(ch);
            let mut found = None;
            if !needle.is_empty() && needle.len() <= units.len() {
                for i in (0..=units.len() - needle.len()).rev() {
                    if units[i..i + needle.len()] == needle[..] {
                        found = Some(i);
                        break;
                    }
                }
            }
            Value::Int(found.map(|i| i as i32).unwrap_or(-1))
        }
        "Ljava/lang/String;->indexOf(II)I" => {
            let units: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let ch = arg_int(args, 1).unwrap_or(-1);
            let from = arg_int(args, 2).unwrap_or(0);
            let needle = unit_needle(ch);
            let idx = find_unit(&units, &needle, from.max(0) as usize);
            Value::Int(idx.map(|i| i as i32).unwrap_or(-1))
        }
        "Ljava/lang/String;->lastIndexOf(II)I" => {
            let units: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let ch = arg_int(args, 1).unwrap_or(-1);
            let from = arg_int(args, 2).unwrap_or(0);
            let needle = unit_needle(ch);
            let mut found = None;
            if from >= 0 && !needle.is_empty() && needle.len() <= units.len() {
                let max_start = (units.len() - needle.len()).min(from as usize);
                for i in (0..=max_start).rev() {
                    if units[i..i + needle.len()] == needle[..] {
                        found = Some(i);
                        break;
                    }
                }
            }
            Value::Int(found.map(|i| i as i32).unwrap_or(-1))
        }
        "Ljava/lang/String;->subSequence(II)Ljava/lang/CharSequence;"
        | "Ljava/lang/StringBuilder;->subSequence(II)Ljava/lang/CharSequence;" => {
            let s = arg_text(vm, args, 0);
            string_subsequence(vm, &s, args)?
        }
        "Ljava/lang/CharSequence;->subSequence(II)Ljava/lang/CharSequence;" => {
            let s = match args.first() {
                Some(Value::Object(o)) => match o.borrow().string.clone() {
                    Some(s) => s,
                    None => vm.value_text(&args[0]),
                },
                _ => String::new(),
            };
            string_subsequence(vm, &s, args)?
        }
        "Ljava/lang/String;->contains(Ljava/lang/CharSequence;)Z" => {
            let units: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let needle: Vec<u16> = arg_text(vm, args, 1).encode_utf16().collect();
            let found = needle.is_empty() || find_unit(&units, &needle, 0).is_some();
            Value::Int(found as i32)
        }
        "Ljava/lang/String;->replace(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Ljava/lang/String;" => {
            let units: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let target: Vec<u16> = arg_text(vm, args, 1).encode_utf16().collect();
            let repl: Vec<u16> = arg_text(vm, args, 2).encode_utf16().collect();
            let mut out: Vec<u16> = Vec::with_capacity(units.len());
            if target.is_empty() {
                for &u in &units {
                    out.extend_from_slice(&repl);
                    out.push(u);
                }
                out.extend_from_slice(&repl);
            } else {
                let mut i = 0;
                while i < units.len() {
                    if i + target.len() <= units.len() && units[i..i + target.len()] == target[..] {
                        out.extend_from_slice(&repl);
                        i += target.len();
                    } else {
                        out.push(units[i]);
                        i += 1;
                    }
                }
            }
            vm.make_string(String::from_utf16_lossy(&out))
        }
        "Ljava/lang/String;->compareTo(Ljava/lang/String;)I" => {
            let a: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let b: Vec<u16> = arg_text(vm, args, 1).encode_utf16().collect();
            Value::Int(compare_units(&a, &b, false))
        }
        "Ljava/lang/String;->compareTo(Ljava/lang/Object;)I" => {
            require_wrapper_arg(args, 1, "Ljava/lang/String;", vm)?;
            let a: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let b: Vec<u16> = arg_text(vm, args, 1).encode_utf16().collect();
            Value::Int(compare_units(&a, &b, false))
        }
        "Ljava/lang/String;->compareToIgnoreCase(Ljava/lang/String;)I" => {
            let a: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let b: Vec<u16> = arg_text(vm, args, 1).encode_utf16().collect();
            Value::Int(compare_units(&a, &b, true))
        }
        "Ljava/lang/String;->equalsIgnoreCase(Ljava/lang/String;)Z" => {
            let a: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let b: Vec<u16> = arg_text(vm, args, 1).encode_utf16().collect();
            let same = a.len() == b.len()
                && a.iter()
                    .zip(b.iter())
                    .all(|(&x, &y)| x == y || fold_case_unit(x) == fold_case_unit(y));
            Value::Int(same as i32)
        }
        "Ljava/lang/String;->regionMatches(ILjava/lang/String;II)Z" => {
            let this: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let other: Vec<u16> = arg_text(vm, args, 2).encode_utf16().collect();
            let (toff, ooff, len) = (
                arg_int(args, 1).unwrap_or(0),
                arg_int(args, 3).unwrap_or(0),
                arg_int(args, 4).unwrap_or(0),
            );
            Value::Int(units_region_matches(&this, toff, &other, ooff, len, false) as i32)
        }
        "Ljava/lang/String;->regionMatches(ZILjava/lang/String;II)Z" => {
            let this: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let other: Vec<u16> = arg_text(vm, args, 3).encode_utf16().collect();
            let ignore = arg_int(args, 1).unwrap_or(0) != 0;
            let (toff, ooff, len) = (
                arg_int(args, 2).unwrap_or(0),
                arg_int(args, 4).unwrap_or(0),
                arg_int(args, 5).unwrap_or(0),
            );
            Value::Int(units_region_matches(&this, toff, &other, ooff, len, ignore) as i32)
        }
        "Ljava/lang/String;->codePointAt(I)I" => {
            let units: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let index = arg_int(args, 1).unwrap_or(-1);
            if index < 0 || index as usize >= units.len() {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            let i = index as usize;
            let u = units[i];
            let cp = if (0xD800..0xDC00).contains(&u)
                && i + 1 < units.len()
                && (0xDC00..0xE000).contains(&units[i + 1])
            {
                0x10000u32 + (((u as u32 - 0xD800) << 10) | (units[i + 1] as u32 - 0xDC00))
            } else {
                u as u32
            };
            Value::Int(cp as i32)
        }
        "Ljava/lang/String;->codePointCount(II)I" => {
            let units: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let begin = arg_int(args, 1).unwrap_or(0);
            let end = arg_int(args, 2).unwrap_or(0);
            if begin < 0 || end > units.len() as i32 || begin > end {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            let mut count = 0;
            let mut i = begin as usize;
            while i < end as usize {
                let u = units[i];
                i += if (0xD800..0xDC00).contains(&u)
                    && i + 1 < end as usize
                    && (0xDC00..0xE000).contains(&units[i + 1])
                {
                    2
                } else {
                    1
                };
                count += 1;
            }
            Value::Int(count)
        }
        "Ljava/lang/String;->toCharArray()[C" => {
            let items: Vec<Value> = arg_text(vm, args, 0)
                .encode_utf16()
                .map(|u| Value::Int(u as i32))
                .collect();
            alloc_value(Object {
                class: "[C".into(),
                array: Some(items),
                ..Default::default()
            })
        }
        "Ljava/lang/String;->getBytes()[B" => {
            let s = arg_text(vm, args, 0);
            let items: Vec<Value> = s
                .as_bytes()
                .iter()
                .map(|&b| Value::Int(b as i8 as i32))
                .collect();
            alloc_value(Object {
                class: "[B".into(),
                array: Some(items),
                ..Default::default()
            })
        }
        "Ljava/lang/String;->getBytes(Ljava/lang/String;)[B" => {
            let s = arg_text(vm, args, 0);
            let name = arg_text(vm, args, 1).to_ascii_lowercase();
            let items: Vec<Value> = if name == "utf-8" || name == "utf8" {
                s.as_bytes().iter().map(|&b| Value::Int(b as i8 as i32)).collect()
            } else {
                s.chars()
                    .map(|ch| {
                        let b = if (ch as u32) < 0x80 { ch as u8 } else { b'?' };
                        Value::Int(b as i8 as i32)
                    })
                    .collect()
            };
            alloc_value(Object {
                class: "[B".into(),
                array: Some(items),
                ..Default::default()
            })
        }
        "Ljava/lang/String;->startsWith(Ljava/lang/String;I)Z" => {
            let units: Vec<u16> = arg_text(vm, args, 0).encode_utf16().collect();
            let prefix: Vec<u16> = arg_text(vm, args, 1).encode_utf16().collect();
            let off = arg_int(args, 2).unwrap_or(-1);
            let ok = off >= 0
                && (off as usize) + prefix.len() <= units.len()
                && units[off as usize..off as usize + prefix.len()] == prefix[..];
            Value::Int(ok as i32)
        }
        "Ljava/lang/String;->join(Ljava/lang/CharSequence;[Ljava/lang/CharSequence;)Ljava/lang/String;" => {
            let delim = args
                .first()
                .map(|v| vm.object_to_string(v))
                .unwrap_or_default();
            let elems: Vec<String> = match args.get(1) {
                Some(Value::Object(o)) => match o.borrow().array.clone() {
                    Some(arr) => arr
                        .iter()
                        .map(|v| match v {
                            Value::Null | Value::Int(0) => "null".to_string(),
                            _ => vm.object_to_string(v),
                        })
                        .collect(),
                    None => Vec::new(),
                },
                _ => Vec::new(),
            };
            vm.make_string(elems.join(&delim))
        }
        "Ljava/lang/String;->split(Ljava/lang/String;)[Ljava/lang/String;" => {
            string_split(vm, args, 0)?
        }
        "Ljava/lang/String;->split(Ljava/lang/String;I)[Ljava/lang/String;" => {
            let limit = arg_int(args, 2).unwrap_or(0);
            string_split(vm, args, limit)?
        }
        "Ljava/lang/String;->matches(Ljava/lang/String;)Z" => {
            let text = arg_text(vm, args, 0);
            let pattern = match args.get(1) {
                Some(v) if !native_nullish(v) => vm.value_text(v),
                _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
            };
            let compiled = rx_compile(&pattern, 0)
                .map_err(|e| pattern_syntax_fault(vm, &pattern, &e))?;
            let chars: Vec<char> = text.chars().collect();
            Value::Int(rx_match_full(&compiled, &chars).is_some() as i32)
        }
        "Ljava/lang/String;->replaceAll(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;" => {
            string_replace_regex(vm, args, true)?
        }
        "Ljava/lang/String;->replaceFirst(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;" => {
            string_replace_regex(vm, args, false)?
        }

        // ---- StringBuilder ----
        "Ljava/lang/StringBuilder;-><init>(I)V" => {
            let cap = arg_int(args, 1).unwrap_or(0);
            if cap < 0 {
                return Err(vm.make_exception("Ljava/lang/NegativeArraySizeException;"));
            }
            builder_set(args, String::new())?;
            return Ok(Some(None));
        }
        "Ljava/lang/StringBuilder;->setLength(I)V" => {
            let s = builder_text(args)?;
            let len = arg_int(args, 1).unwrap_or(0);
            if len < 0 {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            let units: Vec<u16> = s.encode_utf16().collect();
            let target = len as usize;
            let out = if target <= units.len() {
                String::from_utf16_lossy(&units[..target])
            } else {
                let mut padded = units;
                padded.resize(target, 0);
                String::from_utf16_lossy(&padded)
            };
            builder_set(args, out)?;
            return Ok(Some(None));
        }
        "Ljava/lang/StringBuilder;->indexOf(Ljava/lang/String;)I"
        | "Ljava/lang/StringBuilder;->indexOf(Ljava/lang/String;I)I" => {
            let hay: Vec<u16> = builder_text(args)?.encode_utf16().collect();
            if is_null_arg(args, 1) {
                return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
            }
            let needle: Vec<u16> = arg_text(vm, args, 1).encode_utf16().collect();
            let from = arg_int(args, 2).unwrap_or(0).max(0) as usize;
            let found = if needle.is_empty() {
                Some(from.min(hay.len()))
            } else {
                find_unit(&hay, &needle, from)
            };
            Value::Int(found.map(|i| i as i32).unwrap_or(-1))
        }
        "Ljava/lang/StringBuilder;->reverse()Ljava/lang/StringBuilder;" => {
            let s = builder_text(args)?;
            let units: Vec<u16> = s.encode_utf16().collect();
            let mut tokens: Vec<Vec<u16>> = Vec::new();
            let mut i = 0;
            while i < units.len() {
                let u = units[i];
                if (0xD800..0xDC00).contains(&u)
                    && i + 1 < units.len()
                    && (0xDC00..0xE000).contains(&units[i + 1])
                {
                    tokens.push(units[i..i + 2].to_vec());
                    i += 2;
                } else {
                    tokens.push(vec![u]);
                    i += 1;
                }
            }
            tokens.reverse();
            let reversed: Vec<u16> = tokens.into_iter().flatten().collect();
            let out = String::from_utf16_lossy(&reversed);
            builder_set(args, out)?;
            args[0].clone()
        }
        "Ljava/lang/StringBuilder;->insert(ILjava/lang/String;)Ljava/lang/StringBuilder;" => {
            let s = builder_text(args)?;
            let index = arg_int(args, 1).unwrap_or(0);
            let insert = arg_text(vm, args, 2);
            let units: Vec<u16> = s.encode_utf16().collect();
            if index < 0 || index as usize > units.len() {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            let mut out_units: Vec<u16> = Vec::new();
            out_units.extend_from_slice(&units[..index as usize]);
            out_units.extend(insert.encode_utf16());
            out_units.extend_from_slice(&units[index as usize..]);
            builder_set(args, String::from_utf16_lossy(&out_units))?;
            args[0].clone()
        }
        "Ljava/lang/StringBuilder;->charAt(I)C" => {
            let s = builder_text(args)?;
            let index = arg_int(args, 1).unwrap_or(0);
            let units: Vec<u16> = s.encode_utf16().collect();
            if index < 0 || index as usize >= units.len() {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            Value::Int(units[index as usize] as i32)
        }
        "Ljava/lang/StringBuilder;->deleteCharAt(I)Ljava/lang/StringBuilder;" => {
            let s = builder_text(args)?;
            let index = arg_int(args, 1).unwrap_or(0);
            let units: Vec<u16> = s.encode_utf16().collect();
            if index < 0 || index as usize >= units.len() {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            let i = index as usize;
            let mut remove_end = i + 1;
            if (0xD800..0xDC00).contains(&units[i])
                && i + 1 < units.len()
                && (0xDC00..0xE000).contains(&units[i + 1])
            {
                remove_end = i + 2;
            } else if (0xDC00..0xE000).contains(&units[i])
                && i > 0
                && (0xD800..0xDC00).contains(&units[i - 1])
            {
                let mut out_units = Vec::new();
                out_units.extend_from_slice(&units[..i - 1]);
                out_units.extend_from_slice(&units[i + 1..]);
                builder_set(args, String::from_utf16_lossy(&out_units))?;
                return Ok(Some(Some(args[0].clone())));
            }
            let mut out_units = Vec::new();
            out_units.extend_from_slice(&units[..i]);
            out_units.extend_from_slice(&units[remove_end..]);
            builder_set(args, String::from_utf16_lossy(&out_units))?;
            args[0].clone()
        }
        "Ljava/lang/StringBuilder;->delete(II)Ljava/lang/StringBuilder;" => {
            let s = builder_text(args)?;
            let start = arg_int(args, 1).unwrap_or(0);
            let end = arg_int(args, 2).unwrap_or(0);
            let units: Vec<u16> = s.encode_utf16().collect();
            if start < 0 || start as usize > units.len() || start > end {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            let end = (end as usize).min(units.len());
            let mut out_units = Vec::new();
            out_units.extend_from_slice(&units[..start as usize]);
            out_units.extend_from_slice(&units[end..]);
            builder_set(args, String::from_utf16_lossy(&out_units))?;
            args[0].clone()
        }
        "Ljava/lang/StringBuilder;->setCharAt(IC)V" => {
            let s = builder_text(args)?;
            let index = arg_int(args, 1).unwrap_or(0);
            let ch = arg_int(args, 2).unwrap_or(0) as u16;
            let mut units: Vec<u16> = s.encode_utf16().collect();
            if index < 0 || index as usize >= units.len() {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            units[index as usize] = ch;
            builder_set(args, String::from_utf16_lossy(&units))?;
            return Ok(Some(None));
        }
        "Ljava/lang/StringBuilder;->substring(I)Ljava/lang/String;" => {
            let s = builder_text(args)?;
            let start = arg_int(args, 1).unwrap_or(0);
            let units: Vec<u16> = s.encode_utf16().collect();
            if start < 0 || start as usize > units.len() {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            vm.make_string(String::from_utf16_lossy(&units[start as usize..]))
        }
        "Ljava/lang/StringBuilder;->substring(II)Ljava/lang/String;" => {
            let s = builder_text(args)?;
            let start = arg_int(args, 1).unwrap_or(0);
            let end = arg_int(args, 2).unwrap_or(0);
            let units: Vec<u16> = s.encode_utf16().collect();
            if start < 0 || end > units.len() as i32 || start > end {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            vm.make_string(String::from_utf16_lossy(&units[start as usize..end as usize]))
        }
        "Ljava/lang/StringBuilder;->replace(IILjava/lang/String;)Ljava/lang/StringBuilder;" => {
            let s = builder_text(args)?;
            let start = arg_int(args, 1).unwrap_or(0);
            let end = arg_int(args, 2).unwrap_or(0);
            let repl = match args.get(3) {
                Some(Value::Null) | Some(Value::Int(0)) | None => {
                    return Err(vm.make_exception("Ljava/lang/NullPointerException;"));
                }
                Some(v) => vm.value_text(v),
            };
            let units: Vec<u16> = s.encode_utf16().collect();
            if start < 0 || start as usize > units.len() || start > end {
                return Err(vm.make_exception(STRING_INDEX_OOB));
            }
            let end = (end as usize).min(units.len());
            let mut out_units: Vec<u16> = Vec::new();
            out_units.extend_from_slice(&units[..start as usize]);
            out_units.extend(repl.encode_utf16());
            out_units.extend_from_slice(&units[end..]);
            builder_set(args, String::from_utf16_lossy(&out_units))?;
            args[0].clone()
        }
        "Ljava/lang/StringBuilder;->append(Ljava/lang/CharSequence;)Ljava/lang/StringBuilder;" => {
            let add = match args.get(1) {
                Some(Value::Null) | Some(Value::Int(0)) | None => "null".to_string(),
                Some(v) => vm.object_to_string(v),
            };
            let mut out = builder_text(args)?;
            out.push_str(&add);
            builder_set(args, out)?;
            args[0].clone()
        }
        "Ljava/lang/StringBuilder;->append(F)Ljava/lang/StringBuilder;" => {
            let f = arg_float(args, 1).unwrap_or(0.0);
            let mut out = builder_text(args)?;
            out.push_str(&float_to_java_string_f32(f));
            builder_set(args, out)?;
            args[0].clone()
        }
        "Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;" => {
            let d = arg_double(args, 1).unwrap_or(0.0);
            let mut out = builder_text(args)?;
            out.push_str(&float_to_java_string(d));
            builder_set(args, out)?;
            args[0].clone()
        }
        "Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;" => {
            let c = arg_int(args, 1).unwrap_or(0) as u16;
            let mut out = builder_text(args)?;
            out.push_str(&String::from_utf16_lossy(&[c]));
            builder_set(args, out)?;
            args[0].clone()
        }
        "Ljava/lang/StringBuilder;->appendCodePoint(I)Ljava/lang/StringBuilder;" => {
            let cp = arg_int(args, 1).unwrap_or(-1);
            if !(0..=0x10FFFF).contains(&cp) {
                return Err(vm.make_exception("Ljava/lang/IllegalArgumentException;"));
            }
            let mut out = builder_text(args)?;
            if cp <= 0xFFFF {
                out.push_str(&String::from_utf16_lossy(&[cp as u16]));
            } else {
                let c = cp - 0x10000;
                let units = [
                    0xD800 + ((c >> 10) & 0x3FF) as u16,
                    0xDC00 + (c & 0x3FF) as u16,
                ];
                out.push_str(&String::from_utf16_lossy(&units));
            }
            builder_set(args, out)?;
            args[0].clone()
        }

        // ---- Reflection: java.lang.reflect.Array ----
        "Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;[I)Ljava/lang/Object;" => {
            let base = match args.first() {
                Some(Value::Object(o)) => o.borrow().string.clone(),
                _ => None,
            };
            let base = match base {
                Some(d) if !d.is_empty() => d,
                _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
            };
            let dims: Vec<i32> = match args.get(1) {
                Some(Value::Object(o)) => match &o.borrow().array {
                    Some(arr) => arr
                        .iter()
                        .map(|v| vm.int_of(v).unwrap_or(0))
                        .collect(),
                    None => Vec::new(),
                },
                _ => Vec::new(),
            };
            if dims.is_empty() {
                return Err(vm.make_exception("Ljava/lang/IllegalArgumentException;"));
            }
            if dims.iter().any(|&d| d < 0) {
                return Err(vm.make_exception("Ljava/lang/NegativeArraySizeException;"));
            }
            let desc = array_descriptor_for(&base, dims.len());
            build_array(&desc, &dims)?
        }
        "Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;I)Ljava/lang/Object;" => {
            let base = match args.first() {
                Some(Value::Object(o)) => o.borrow().string.clone(),
                _ => None,
            };
            let base = match base {
                Some(d) if !d.is_empty() => d,
                _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
            };
            let len = arg_int(args, 1).unwrap_or(0);
            if len < 0 {
                return Err(vm.make_exception("Ljava/lang/NegativeArraySizeException;"));
            }
            let desc = array_descriptor_for(&base, 1);
            build_array(&desc, &[len])?
        }
        "Ljava/lang/reflect/Array;->getLength(Ljava/lang/Object;)I" => match args.first() {
            Some(Value::Object(o)) => match &o.borrow().array {
                Some(a) => Value::Int(a.len() as i32),
                None => return Err(vm.make_exception("Ljava/lang/IllegalArgumentException;")),
            },
            _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
        },

        // ---- Reflection: Object.getClass / Class ----
        "Ljava/lang/Object;->getClass()Ljava/lang/Class;" => {
            let desc = match args.first() {
                Some(Value::Object(o)) => o.borrow().class.clone(),
                _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
            };
            alloc_value(Object {
                class: "Ljava/lang/Class;".into(),
                string: Some(desc),
                ..Default::default()
            })
        }
        "Ljava/lang/Class;->getName()Ljava/lang/String;" => {
            let desc = class_desc_arg(args)?;
            vm.make_string(class_name_of(&desc))
        }
        "Ljava/lang/Class;->getSimpleName()Ljava/lang/String;" => {
            let desc = class_desc_arg(args)?;
            vm.make_string(class_simple_name_of(&desc))
        }
        "Ljava/lang/Class;->isArray()Z" => {
            let desc = class_desc_arg(args)?;
            Value::Int(desc.starts_with('[') as i32)
        }
        "Ljava/lang/Class;->isPrimitive()Z" => {
            let desc = class_desc_arg(args)?;
            Value::Int(primitive_name(&desc).is_some() as i32)
        }
        "Ljava/lang/Class;->getComponentType()Ljava/lang/Class;" => {
            let desc = class_desc_arg(args)?;
            match desc.strip_prefix('[') {
                Some(comp) => alloc_value(Object {
                    class: "Ljava/lang/Class;".into(),
                    string: Some(comp.to_string()),
                    ..Default::default()
                }),
                None => Value::Null,
            }
        }

        // ---- Reflection: Class lookup and member discovery ----
        "Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;"
        | "Ljava/lang/Class;->forName(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;" => {
            let name = match args.first() {
                Some(Value::Object(o)) => o.borrow().string.clone().unwrap_or_default(),
                Some(Value::Null) | Some(Value::Int(0)) | None => {
                    return Err(vm.make_exception("Ljava/lang/NullPointerException;"))
                }
                _ => return Err(vm.make_exception("Ljava/lang/ClassNotFoundException;")),
            };
            let desc = for_name_desc(&name);
            if !vm.reflect_class_exists(&desc) {
                return Err(vm.make_exception("Ljava/lang/ClassNotFoundException;"));
            }
            reflect_class_value(&desc)
        }
        "Ljava/lang/Class;->getDeclaredMethods()[Ljava/lang/reflect/Method;" => {
            let desc = class_desc_arg(args)?;
            let items: Vec<Value> = vm
                .reflect_declared_methods(&desc)
                .iter()
                .map(|m| reflect_method_value(vm, &desc, m))
                .collect();
            reflect_array_of("[Ljava/lang/reflect/Method;", items)
        }
        "Ljava/lang/Class;->getMethods()[Ljava/lang/reflect/Method;" => {
            let desc = class_desc_arg(args)?;
            let mut items = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for c in reflect_class_chain(vm, &desc) {
                for m in vm.reflect_declared_methods(&c) {
                    if seen.insert(format!("{}{}", m.name, m.proto)) {
                        items.push(reflect_method_value(vm, &c, &m));
                    }
                }
            }
            reflect_array_of("[Ljava/lang/reflect/Method;", items)
        }
        "Ljava/lang/Class;->getDeclaredFields()[Ljava/lang/reflect/Field;" => {
            let desc = class_desc_arg(args)?;
            let items: Vec<Value> = vm
                .reflect_declared_fields(&desc)
                .iter()
                .map(|f| reflect_field_value(vm, &desc, f))
                .collect();
            reflect_array_of("[Ljava/lang/reflect/Field;", items)
        }
        "Ljava/lang/Class;->getFields()[Ljava/lang/reflect/Field;" => {
            let desc = class_desc_arg(args)?;
            let mut items = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for c in reflect_class_chain(vm, &desc) {
                for f in vm.reflect_declared_fields(&c) {
                    if seen.insert(format!("{}:{}", f.name, f.ftype)) {
                        items.push(reflect_field_value(vm, &c, &f));
                    }
                }
            }
            reflect_array_of("[Ljava/lang/reflect/Field;", items)
        }
        "Ljava/lang/Class;->getDeclaredConstructors()[Ljava/lang/reflect/Constructor;"
        | "Ljava/lang/Class;->getConstructors()[Ljava/lang/reflect/Constructor;" => {
            let desc = class_desc_arg(args)?;
            let items: Vec<Value> = vm
                .reflect_declared_constructors(&desc)
                .iter()
                .map(|p| reflect_constructor_value(vm, &desc, p))
                .collect();
            reflect_array_of("[Ljava/lang/reflect/Constructor;", items)
        }
        "Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;"
        | "Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;" => {
            let desc = class_desc_arg(args)?;
            let name = reflect_string_arg(args, 1)?;
            let want = reflect_class_array_descs(args.get(2).unwrap_or(&Value::Null));
            let search_supers = key.contains("->getMethod(");
            match reflect_find_method(vm, &desc, &name, &want, search_supers) {
                Some((c, m)) => reflect_method_value(vm, &c, &m),
                None => return Err(vm.make_exception("Ljava/lang/NoSuchMethodException;")),
            }
        }
        "Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;" => {
            let desc = class_desc_arg(args)?;
            let name = reflect_string_arg(args, 1)?;
            match vm
                .reflect_declared_fields(&desc)
                .into_iter()
                .find(|f| f.name == name)
            {
                Some(f) => reflect_field_value(vm, &desc, &f),
                None => return Err(vm.make_exception("Ljava/lang/NoSuchFieldException;")),
            }
        }
        "Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;" => {
            let desc = class_desc_arg(args)?;
            let name = reflect_string_arg(args, 1)?;
            let mut found = None;
            for c in reflect_class_chain(vm, &desc) {
                if let Some(f) = vm.reflect_declared_fields(&c).into_iter().find(|f| f.name == name) {
                    found = Some((c, f));
                    break;
                }
            }
            match found {
                Some((c, f)) => reflect_field_value(vm, &c, &f),
                None => return Err(vm.make_exception("Ljava/lang/NoSuchFieldException;")),
            }
        }
        "Ljava/lang/Class;->getDeclaredConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;"
        | "Ljava/lang/Class;->getConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;" => {
            let desc = class_desc_arg(args)?;
            let want = reflect_class_array_descs(args.get(1).unwrap_or(&Value::Null));
            match reflect_find_constructor(vm, &desc, &want) {
                Some(p) => reflect_constructor_value(vm, &desc, &p),
                None => return Err(vm.make_exception("Ljava/lang/NoSuchMethodException;")),
            }
        }
        "Ljava/lang/Class;->newInstance()Ljava/lang/Object;" => {
            let desc = class_desc_arg(args)?;
            let proto = match reflect_find_constructor(vm, &desc, &[]) {
                Some(p) => p,
                None => return Err(vm.make_exception("Ljava/lang/InstantiationException;")),
            };
            let obj = vm.new_object(&desc)?;
            vm.call_method(&desc, "<init>", &proto, &[obj.clone()])?;
            obj
        }
        "Ljava/lang/Class;->getDeclaredClasses()[Ljava/lang/Class;"
        | "Ljava/lang/Class;->getClasses()[Ljava/lang/Class;" => {
            reflect_array_of("[Ljava/lang/Class;", Vec::new())
        }

        // ---- Reflection: java.lang.reflect.Method ----
        "Ljava/lang/reflect/Method;->getName()Ljava/lang/String;" => {
            let m = args
                .first()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            vm.make_string(reflect_str_field(m, "name").unwrap_or_default())
        }
        "Ljava/lang/reflect/Method;->getDeclaringClass()Ljava/lang/Class;" => args
            .first()
            .and_then(|m| get_obj_field(m, "declaringClass"))
            .unwrap_or(Value::Null),
        "Ljava/lang/reflect/Method;->getParameterTypes()[Ljava/lang/Class;" => args
            .first()
            .and_then(|m| get_obj_field(m, "paramTypes"))
            .unwrap_or_else(|| reflect_array_of("[Ljava/lang/Class;", Vec::new())),
        "Ljava/lang/reflect/Method;->getReturnType()Ljava/lang/Class;" => args
            .first()
            .and_then(|m| get_obj_field(m, "returnType"))
            .unwrap_or(Value::Null),
        "Ljava/lang/reflect/Method;->getParameterCount()I" => {
            let n = args
                .first()
                .and_then(|m| get_obj_field(m, "paramTypes"))
                .and_then(|v| match v {
                    Value::Object(o) => o.borrow().array.as_ref().map(|a| a.len()),
                    _ => None,
                })
                .unwrap_or(0);
            Value::Int(n as i32)
        }
        "Ljava/lang/reflect/Method;->getExceptionTypes()[Ljava/lang/Class;" => {
            reflect_array_of("[Ljava/lang/Class;", Vec::new())
        }
        "Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;" => {
            let m = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let decl = reflect_declaring_desc(&m)
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let name = reflect_str_field(&m, "name").unwrap_or_default();
            let proto = reflect_str_field(&m, "proto").unwrap_or_default();
            let is_static = matches!(get_obj_field(&m, "isStatic"), Some(Value::Int(1)));
            let receiver = args.get(1).cloned().unwrap_or(Value::Null);
            let unpacked = adapt_reflect_args(&proto, reflect_args_array(args, 2));
            let mut call_args = Vec::with_capacity(unpacked.len() + 1);
            let mut cls = decl.clone();
            if !is_static {
                match &receiver {
                    Value::Object(o) => {
                        let rc = o.borrow().class.clone();
                        if vm.reflect_has_method(&rc, &name, &proto) {
                            cls = rc;
                        }
                        call_args.push(receiver.clone());
                    }
                    _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
                }
            }
            call_args.extend(unpacked);
            let ret = vm.call_method(&cls, &name, &proto, &call_args)?;
            let ret_desc = proto_return(&proto);
            box_reflect_value(vm, &ret_desc, ret.unwrap_or(Value::Null))?
        }
        "Ljava/lang/reflect/Method;->setAccessible(Z)V"
        | "Ljava/lang/reflect/Constructor;->setAccessible(Z)V"
        | "Ljava/lang/reflect/Field;->setAccessible(Z)V"
        | "Ljava/lang/reflect/AccessibleObject;->setAccessible(Z)V"
        | "Ljava/lang/reflect/AccessibleObject;->setAccessible([Ljava/lang/reflect/AccessibleObject;Z)V" => {
            return Ok(Some(None));
        }
        "Ljava/lang/reflect/Method;->isAccessible()Z"
        | "Ljava/lang/reflect/Constructor;->isAccessible()Z"
        | "Ljava/lang/reflect/Field;->isAccessible()Z"
        | "Ljava/lang/reflect/AccessibleObject;->isAccessible()Z"
        | "Ljava/lang/reflect/Method;->isVarArgs()Z"
        | "Ljava/lang/reflect/Constructor;->isVarArgs()Z"
        | "Ljava/lang/reflect/Method;->isSynthetic()Z"
        | "Ljava/lang/reflect/Method;->isBridge()Z" => Value::Int(0),
        "Ljava/lang/reflect/Method;->getModifiers()I"
        | "Ljava/lang/reflect/Constructor;->getModifiers()I"
        | "Ljava/lang/reflect/Field;->getModifiers()I" => Value::Int(0),
        "Ljava/lang/reflect/Method;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/Field;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/Constructor;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/AccessibleObject;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/AnnotatedElement;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/Class;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;" => Value::Null,
        "Ljava/lang/reflect/Method;->isAnnotationPresent(Ljava/lang/Class;)Z"
        | "Ljava/lang/reflect/Field;->isAnnotationPresent(Ljava/lang/Class;)Z"
        | "Ljava/lang/reflect/Constructor;->isAnnotationPresent(Ljava/lang/Class;)Z"
        | "Ljava/lang/reflect/AccessibleObject;->isAnnotationPresent(Ljava/lang/Class;)Z"
        | "Ljava/lang/reflect/AnnotatedElement;->isAnnotationPresent(Ljava/lang/Class;)Z"
        | "Ljava/lang/Class;->isAnnotationPresent(Ljava/lang/Class;)Z" => Value::Int(0),
        "Ljava/lang/reflect/Method;->getDeclaredAnnotations()[Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/Method;->getAnnotations()[Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/Field;->getDeclaredAnnotations()[Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/Field;->getAnnotations()[Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/Constructor;->getDeclaredAnnotations()[Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/Constructor;->getAnnotations()[Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/AccessibleObject;->getDeclaredAnnotations()[Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/AccessibleObject;->getAnnotations()[Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/AnnotatedElement;->getDeclaredAnnotations()[Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/reflect/AnnotatedElement;->getAnnotations()[Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/Class;->getDeclaredAnnotations()[Ljava/lang/annotation/Annotation;"
        | "Ljava/lang/Class;->getAnnotations()[Ljava/lang/annotation/Annotation;" => {
            reflect_array_of("[Ljava/lang/annotation/Annotation;", Vec::new())
        }

        // ---- Reflection: java.lang.reflect.Field ----
        "Ljava/lang/reflect/Field;->getName()Ljava/lang/String;" => {
            let f = args
                .first()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            vm.make_string(reflect_str_field(f, "name").unwrap_or_default())
        }
        "Ljava/lang/reflect/Field;->getDeclaringClass()Ljava/lang/Class;" => args
            .first()
            .and_then(|f| get_obj_field(f, "declaringClass"))
            .unwrap_or(Value::Null),
        "Ljava/lang/reflect/Field;->getType()Ljava/lang/Class;" => args
            .first()
            .and_then(|f| get_obj_field(f, "type"))
            .unwrap_or(Value::Null),
        "Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;" => {
            let f = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let raw = reflect_field_read(vm, &f, args.get(1))?;
            let ftype = reflect_field_parts(&f).map(|p| p.2).unwrap_or_default();
            box_reflect_value(vm, &ftype, raw)?
        }
        "Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V" => {
            let f = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let val = args.get(2).cloned().unwrap_or(Value::Null);
            reflect_field_write(vm, &f, args.get(1), val)?;
            return Ok(Some(None));
        }
        "Ljava/lang/reflect/Field;->getInt(Ljava/lang/Object;)I"
        | "Ljava/lang/reflect/Field;->getShort(Ljava/lang/Object;)S"
        | "Ljava/lang/reflect/Field;->getByte(Ljava/lang/Object;)B"
        | "Ljava/lang/reflect/Field;->getChar(Ljava/lang/Object;)C"
        | "Ljava/lang/reflect/Field;->getBoolean(Ljava/lang/Object;)Z" => {
            let f = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let raw = reflect_field_read(vm, &f, args.get(1))?;
            Value::Int(arg_int(std::slice::from_ref(&raw), 0).unwrap_or(0))
        }
        "Ljava/lang/reflect/Field;->getLong(Ljava/lang/Object;)J" => {
            let f = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let raw = reflect_field_read(vm, &f, args.get(1))?;
            Value::Long(arg_long(std::slice::from_ref(&raw), 0).unwrap_or(0))
        }
        "Ljava/lang/reflect/Field;->getFloat(Ljava/lang/Object;)F" => {
            let f = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let raw = reflect_field_read(vm, &f, args.get(1))?;
            Value::Float(arg_float(std::slice::from_ref(&raw), 0).unwrap_or(0.0))
        }
        "Ljava/lang/reflect/Field;->getDouble(Ljava/lang/Object;)D" => {
            let f = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let raw = reflect_field_read(vm, &f, args.get(1))?;
            Value::Double(arg_double(std::slice::from_ref(&raw), 0).unwrap_or(0.0))
        }
        "Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V"
        | "Ljava/lang/reflect/Field;->setShort(Ljava/lang/Object;S)V"
        | "Ljava/lang/reflect/Field;->setByte(Ljava/lang/Object;B)V"
        | "Ljava/lang/reflect/Field;->setChar(Ljava/lang/Object;C)V"
        | "Ljava/lang/reflect/Field;->setBoolean(Ljava/lang/Object;Z)V" => {
            let f = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let val = Value::Int(arg_int(args, 2).unwrap_or(0));
            reflect_field_write(vm, &f, args.get(1), val)?;
            return Ok(Some(None));
        }
        "Ljava/lang/reflect/Field;->setLong(Ljava/lang/Object;J)V" => {
            let f = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let val = Value::Long(arg_long(args, 2).unwrap_or(0));
            reflect_field_write(vm, &f, args.get(1), val)?;
            return Ok(Some(None));
        }
        "Ljava/lang/reflect/Field;->setFloat(Ljava/lang/Object;F)V" => {
            let f = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let val = Value::Float(arg_float(args, 2).unwrap_or(0.0));
            reflect_field_write(vm, &f, args.get(1), val)?;
            return Ok(Some(None));
        }
        "Ljava/lang/reflect/Field;->setDouble(Ljava/lang/Object;D)V" => {
            let f = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let val = Value::Double(arg_double(args, 2).unwrap_or(0.0));
            reflect_field_write(vm, &f, args.get(1), val)?;
            return Ok(Some(None));
        }

        // ---- Reflection: java.lang.reflect.Constructor ----
        "Ljava/lang/reflect/Constructor;->getName()Ljava/lang/String;" => {
            let c = args
                .first()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let decl = reflect_declaring_desc(c).unwrap_or_default();
            vm.make_string(class_name_of(&decl))
        }
        "Ljava/lang/reflect/Constructor;->getDeclaringClass()Ljava/lang/Class;" => args
            .first()
            .and_then(|c| get_obj_field(c, "declaringClass"))
            .unwrap_or(Value::Null),
        "Ljava/lang/reflect/Constructor;->getParameterTypes()[Ljava/lang/Class;" => args
            .first()
            .and_then(|c| get_obj_field(c, "paramTypes"))
            .unwrap_or_else(|| reflect_array_of("[Ljava/lang/Class;", Vec::new())),
        "Ljava/lang/reflect/Constructor;->newInstance([Ljava/lang/Object;)Ljava/lang/Object;" => {
            let ctor = args
                .first()
                .cloned()
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let decl = reflect_declaring_desc(&ctor)
                .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
            let proto = reflect_str_field(&ctor, "proto").unwrap_or_else(|| "()V".into());
            let unpacked = adapt_reflect_args(&proto, reflect_args_array(args, 1));
            let obj = vm.new_object(&decl)?;
            let mut call_args = Vec::with_capacity(unpacked.len() + 1);
            call_args.push(obj.clone());
            call_args.extend(unpacked);
            vm.call_method(&decl, "<init>", &proto, &call_args)?;
            obj
        }

        // ---- java.util.Arrays ----
        "Ljava/util/Arrays;->deepToString([Ljava/lang/Object;)Ljava/lang/String;" => {
            if native_nullish(args.first().unwrap_or(&Value::Null)) {
                return Ok(Some(Some(vm.make_string("null".into()))));
            }
            let mut seen = Vec::new();
            let text = deep_array_to_string(vm, &args[0], &mut seen)?;
            vm.make_string(text)
        }

        // ---- java.util.regex.Pattern ----
        "Ljava/util/regex/Pattern;->compile(Ljava/lang/String;)Ljava/util/regex/Pattern;" => {
            pattern_compile(vm, args, 0)?
        }
        "Ljava/util/regex/Pattern;->compile(Ljava/lang/String;I)Ljava/util/regex/Pattern;" => {
            pattern_compile(vm, args, arg_int(args, 1).unwrap_or(0))?
        }
        "Ljava/util/regex/Pattern;->quote(Ljava/lang/String;)Ljava/lang/String;" => {
            let s = match args.first() {
                Some(v) if !native_nullish(v) => vm.value_text(v),
                _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
            };
            vm.make_string(format!("\\Q{}\\E", s.replace("\\E", "\\E\\\\E\\Q")))
        }
        "Ljava/util/regex/Pattern;->matcher(Ljava/lang/CharSequence;)Ljava/util/regex/Matcher;" => {
            pattern_matcher(vm, args)?
        }
        "Ljava/util/regex/Pattern;->matches(Ljava/lang/String;Ljava/lang/CharSequence;)Z" => {
            let pattern = match args.first() {
                Some(v) if !native_nullish(v) => vm.value_text(v),
                _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
            };
            let text = match args.get(1) {
                Some(v) if !native_nullish(v) => vm.object_to_string(v),
                _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
            };
            let compiled = rx_compile(&pattern, 0)
                .map_err(|e| pattern_syntax_fault(vm, &pattern, &e))?;
            let chars: Vec<char> = text.chars().collect();
            Value::Int(rx_match_full(&compiled, &chars).is_some() as i32)
        }
        "Ljava/util/regex/Pattern;->pattern()Ljava/lang/String;" => {
            vm.make_string(pattern_source(vm, args.first()))
        }
        "Ljava/util/regex/Pattern;->split(Ljava/lang/CharSequence;)[Ljava/lang/String;" => {
            pattern_split(vm, args, 0)?
        }
        "Ljava/util/regex/Pattern;->split(Ljava/lang/CharSequence;I)[Ljava/lang/String;" => {
            pattern_split(vm, args, arg_int(args, 2).unwrap_or(0))?
        }

        // ---- java.util.regex.Matcher ----
        "Ljava/util/regex/Matcher;->matches()Z" => matcher_matches(vm, args)?,
        "Ljava/util/regex/Matcher;->find()Z" => matcher_find(vm, args, None)?,
        "Ljava/util/regex/Matcher;->find(I)Z" => {
            matcher_find(vm, args, Some(arg_int(args, 1).unwrap_or(0)))?
        }
        "Ljava/util/regex/Matcher;->group()Ljava/lang/String;" => matcher_group(vm, args, 0)?,
        "Ljava/util/regex/Matcher;->group(I)Ljava/lang/String;" => {
            matcher_group(vm, args, arg_int(args, 1).unwrap_or(0))?
        }
        "Ljava/util/regex/Matcher;->start()I" => matcher_span(vm, args, true, None)?,
        "Ljava/util/regex/Matcher;->start(I)I" => {
            matcher_span(vm, args, true, Some(arg_int(args, 1).unwrap_or(0)))?
        }
        "Ljava/util/regex/Matcher;->end()I" => matcher_span(vm, args, false, None)?,
        "Ljava/util/regex/Matcher;->end(I)I" => {
            matcher_span(vm, args, false, Some(arg_int(args, 1).unwrap_or(0)))?
        }
        "Ljava/util/regex/Matcher;->groupCount()I" => {
            Value::Int(matcher_group_count(vm, args.first()))
        }
        "Ljava/util/regex/Matcher;->reset()Ljava/util/regex/Matcher;" => {
            let m = args.first().cloned().unwrap_or(Value::Null);
            matcher_reset(vm, &m, None);
            m
        }
        "Ljava/util/regex/Matcher;->reset(Ljava/lang/CharSequence;)Ljava/util/regex/Matcher;" => {
            let m = args.first().cloned().unwrap_or(Value::Null);
            let input = match args.get(1) {
                Some(v) if !native_nullish(v) => v.clone(),
                _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
            };
            matcher_reset(vm, &m, Some(input));
            m
        }

        _ => return Ok(None),
    };
    Ok(Some(Some(ret)))
}

fn deep_array_to_string(vm: &mut Vm, v: &Value, seen: &mut Vec<usize>) -> VRes<String> {
    let (o, is_array, ptr, elem_is_prim) = match v {
        Value::Object(o) => {
            let ob = o.borrow();
            let elem = ob.class.strip_prefix('[').unwrap_or("");
            let prim = matches!(elem, "Z" | "B" | "C" | "S" | "I" | "J" | "F" | "D");
            (o.clone(), ob.array.is_some(), Rc::as_ptr(o) as usize, prim)
        }
        _ => return Ok(java_value_text(vm, v)),
    };
    if !is_array {
        return Ok(java_value_text(vm, v));
    }
    if seen.contains(&ptr) {
        return Ok("[...]".into());
    }
    seen.push(ptr);
    let elems: Vec<Value> = o.borrow().array.clone().unwrap_or_default();
    let mut parts = Vec::with_capacity(elems.len());
    let mut err: Option<Fault> = None;
    for e in elems {
        if !elem_is_prim && matches!(e, Value::Null | Value::Int(0)) {
            parts.push("null".into());
            continue;
        }
        match deep_array_to_string(vm, &e, seen) {
            Ok(s) => parts.push(s),
            Err(f) => {
                err = Some(f);
                break;
            }
        }
    }
    seen.pop();
    if let Some(f) = err {
        return Err(f);
    }
    Ok(format!("[{}]", parts.join(", ")))
}

fn java_value_text(vm: &mut Vm, v: &Value) -> String {
    vm.object_to_string(v)
}

fn for_name_desc(name: &str) -> String {
    if name.starts_with('[') {
        name.replace('.', "/")
    } else {
        format!("L{};", name.replace('.', "/"))
    }
}

fn reflect_class_value(desc: &str) -> Value {
    alloc_value(Object {
        class: "Ljava/lang/Class;".into(),
        string: Some(desc.to_string()),
        ..Default::default()
    })
}

fn reflect_array_of(class: &str, items: Vec<Value>) -> Value {
    alloc_value(Object {
        class: class.to_string(),
        array: Some(items),
        ..Default::default()
    })
}

fn reflect_class_array(descs: &[String]) -> Value {
    reflect_array_of(
        "[Ljava/lang/Class;",
        descs.iter().map(|d| reflect_class_value(d)).collect(),
    )
}

fn get_obj_field(v: &Value, key: &str) -> Option<Value> {
    if let Value::Object(o) = v {
        return o.borrow().fields.get(key).cloned();
    }
    None
}

fn reflect_str_field(v: &Value, key: &str) -> Option<String> {
    match get_obj_field(v, key)? {
        Value::Object(o) => o.borrow().string.clone(),
        _ => None,
    }
}

fn reflect_declaring_desc(v: &Value) -> Option<String> {
    match get_obj_field(v, "declaringClass")? {
        Value::Object(o) => o.borrow().string.clone(),
        _ => None,
    }
}

fn reflect_string_arg(args: &[Value], i: usize) -> VRes<String> {
    match args.get(i) {
        Some(Value::Object(o)) => Ok(o.borrow().string.clone().unwrap_or_default()),
        _ => Err(Fault::Exc(alloc_value(Object {
            class: "Ljava/lang/NullPointerException;".into(),
            ..Default::default()
        }))),
    }
}

fn reflect_class_array_descs(v: &Value) -> Vec<Option<String>> {
    if let Value::Object(o) = v {
        if let Some(arr) = &o.borrow().array {
            return arr
                .iter()
                .map(|e| match e {
                    Value::Object(eo) => eo.borrow().string.clone(),
                    _ => None,
                })
                .collect();
        }
    }
    Vec::new()
}

fn reflect_args_array(args: &[Value], i: usize) -> Vec<Value> {
    match args.get(i) {
        Some(Value::Object(o)) => o.borrow().array.clone().unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn proto_params(proto: &str) -> Vec<String> {
    let inner = match proto.find('(') {
        Some(start) => {
            let rest = &proto[start + 1..];
            match rest.find(')') {
                Some(end) => &rest[..end],
                None => rest,
            }
        }
        None => "",
    };
    let bytes = inner.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        while i < bytes.len() && bytes[i] == b'[' {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'L' {
            while i < bytes.len() && bytes[i] != b';' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
        } else if i < bytes.len() {
            i += 1;
        }
        out.push(inner[start..i].to_string());
    }
    out
}

fn proto_return(proto: &str) -> String {
    match proto.find(')') {
        Some(i) => proto[i + 1..].to_string(),
        None => "V".into(),
    }
}

fn params_match(proto: &str, want: &[Option<String>]) -> bool {
    let got = proto_params(proto);
    got.len() == want.len()
        && got
            .iter()
            .zip(want)
            .all(|(g, w)| w.as_deref() == Some(g.as_str()))
}

fn reflect_method_value(vm: &Vm, decl: &str, meta: &ReflectMethodMeta) -> Value {
    let params = proto_params(&meta.proto);
    let ret = proto_return(&meta.proto);
    let obj = alloc_value(Object {
        class: "Ljava/lang/reflect/Method;".into(),
        ..Default::default()
    });
    if let Value::Object(o) = &obj {
        let mut b = o.borrow_mut();
        b.fields
            .insert("declaringClass".into(), reflect_class_value(decl));
        b.fields
            .insert("name".into(), vm.make_string(meta.name.clone()));
        b.fields
            .insert("proto".into(), vm.make_string(meta.proto.clone()));
        b.fields
            .insert("paramTypes".into(), reflect_class_array(&params));
        b.fields
            .insert("returnType".into(), reflect_class_value(&ret));
        b.fields
            .insert("isStatic".into(), Value::Int(meta.is_static as i32));
    }
    obj
}

fn reflect_field_value(vm: &Vm, decl: &str, meta: &ReflectFieldMeta) -> Value {
    let obj = alloc_value(Object {
        class: "Ljava/lang/reflect/Field;".into(),
        ..Default::default()
    });
    if let Value::Object(o) = &obj {
        let mut b = o.borrow_mut();
        b.fields
            .insert("declaringClass".into(), reflect_class_value(decl));
        b.fields
            .insert("name".into(), vm.make_string(meta.name.clone()));
        b.fields
            .insert("type".into(), reflect_class_value(&meta.ftype));
        b.fields
            .insert("isStatic".into(), Value::Int(meta.is_static as i32));
    }
    obj
}

fn reflect_constructor_value(vm: &Vm, decl: &str, proto: &str) -> Value {
    let params = proto_params(proto);
    let obj = alloc_value(Object {
        class: "Ljava/lang/reflect/Constructor;".into(),
        ..Default::default()
    });
    if let Value::Object(o) = &obj {
        let mut b = o.borrow_mut();
        b.fields
            .insert("declaringClass".into(), reflect_class_value(decl));
        b.fields
            .insert("proto".into(), vm.make_string(proto.to_string()));
        b.fields
            .insert("paramTypes".into(), reflect_class_array(&params));
    }
    obj
}

fn reflect_class_chain(vm: &Vm, desc: &str) -> Vec<String> {
    let mut chain = vec![desc.to_string()];
    let mut cur = vm.reflect_superclass(desc);
    let mut guard = 0;
    while let Some(s) = cur {
        if guard >= 64 || chain.contains(&s) {
            break;
        }
        guard += 1;
        cur = vm.reflect_superclass(&s);
        chain.push(s);
    }
    chain
}

fn reflect_find_method(
    vm: &Vm,
    desc: &str,
    name: &str,
    want: &[Option<String>],
    search_supers: bool,
) -> Option<(String, ReflectMethodMeta)> {
    let chain = if search_supers {
        reflect_class_chain(vm, desc)
    } else {
        vec![desc.to_string()]
    };
    for c in chain {
        for m in vm.reflect_declared_methods(&c) {
            if m.name == name && params_match(&m.proto, want) {
                return Some((c, m));
            }
        }
    }
    None
}

fn reflect_find_constructor(vm: &Vm, desc: &str, want: &[Option<String>]) -> Option<String> {
    vm.reflect_declared_constructors(desc)
        .into_iter()
        .find(|p| params_match(p, want))
}

fn reflect_field_parts(fv: &Value) -> Option<(String, String, String, bool)> {
    let decl = reflect_declaring_desc(fv)?;
    let name = reflect_str_field(fv, "name")?;
    let ftype = match get_obj_field(fv, "type")? {
        Value::Object(o) => o.borrow().string.clone()?,
        _ => return None,
    };
    let is_static = matches!(get_obj_field(fv, "isStatic"), Some(Value::Int(1)));
    Some((decl, name, ftype, is_static))
}

fn reflect_field_read(vm: &mut Vm, fv: &Value, receiver: Option<&Value>) -> VRes<Value> {
    let (decl, name, ftype, is_static) = reflect_field_parts(fv)
        .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
    if is_static {
        return vm.reflect_get_static(&decl, &name, &ftype);
    }
    let obj = match receiver {
        Some(v @ Value::Object(_)) => v,
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    Ok(reflect_read_instance(obj, &decl, &name, &ftype)
        .unwrap_or_else(|| default_value(&ftype)))
}

fn reflect_field_write(
    vm: &mut Vm,
    fv: &Value,
    receiver: Option<&Value>,
    raw: Value,
) -> VRes<()> {
    let (decl, name, ftype, is_static) = reflect_field_parts(fv)
        .ok_or_else(|| vm.make_exception("Ljava/lang/NullPointerException;"))?;
    let value = if ftype.starts_with('L') || ftype.starts_with('[') {
        raw
    } else {
        unbox_reflect_value(&raw)
    };
    if is_static {
        vm.reflect_set_static(&decl, &name, &ftype, value)?;
        return Ok(());
    }
    let obj = match receiver {
        Some(v @ Value::Object(_)) => v,
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    reflect_write_instance(obj, &decl, &name, &ftype, value);
    Ok(())
}

fn reflect_read_instance(obj: &Value, decl: &str, name: &str, ftype: &str) -> Option<Value> {
    if let Value::Object(o) = obj {
        let b = o.borrow();
        let key = format!("{decl}->{name}:{ftype}");
        if let Some(v) = b.fields.get(&key) {
            return Some(v.clone());
        }
        if let Some(v) = b.fields.get(name) {
            return Some(v.clone());
        }
        let suffix = format!("->{name}:{ftype}");
        for (k, v) in b.fields.iter() {
            if k.ends_with(&suffix) {
                return Some(v.clone());
            }
        }
    }
    None
}

fn reflect_write_instance(obj: &Value, decl: &str, name: &str, ftype: &str, v: Value) {
    if let Value::Object(o) = obj {
        let suffix = format!("->{name}:{ftype}");
        let key = format!("{decl}->{name}:{ftype}");
        let mut b = o.borrow_mut();
        let existing = b.fields.keys().find(|k| k.ends_with(&suffix)).cloned();
        match existing {
            Some(k) => {
                b.fields.insert(k, v);
            }
            None => {
                b.fields.insert(key, v);
            }
        }
    }
}

fn box_reflect_value(vm: &mut Vm, desc: &str, v: Value) -> VRes<Value> {
    let cls = match desc {
        "V" => return Ok(Value::Null),
        "Z" => "Ljava/lang/Boolean;",
        "B" => "Ljava/lang/Byte;",
        "C" => "Ljava/lang/Character;",
        "S" => "Ljava/lang/Short;",
        "I" => "Ljava/lang/Integer;",
        "J" => "Ljava/lang/Long;",
        "F" => "Ljava/lang/Float;",
        "D" => "Ljava/lang/Double;",
        _ => return Ok(v),
    };
    let obj = vm.new_object(cls)?;
    vm.field_set(&obj, "value", v);
    Ok(obj)
}

fn adapt_reflect_args(proto: &str, args: Vec<Value>) -> Vec<Value> {
    let params = proto_params(proto);
    args.into_iter()
        .enumerate()
        .map(|(i, v)| {
            let prim = params
                .get(i)
                .map(|p| !p.starts_with('L') && !p.starts_with('['))
                .unwrap_or(false);
            if prim {
                unbox_reflect_value(&v)
            } else {
                v
            }
        })
        .collect()
}

fn unbox_reflect_value(v: &Value) -> Value {
    if let Value::Object(o) = v {
        let b = o.borrow();
        if let Some(inner) = b.fields.get("value") {
            return inner.clone();
        }
    }
    v.clone()
}

// `sget-object` fallback for the primitive class constants (`Integer.TYPE`
// etc.) that javac/D8 emit for `int.class`. The VM's static-field lookup must
// consult this before falling back to the null default.
#[allow(dead_code)]
pub(crate) fn static_field(key: &str) -> Option<Value> {
    let desc = match key {
        "Ljava/lang/Boolean;->TYPE:Ljava/lang/Class;" => "Z",
        "Ljava/lang/Byte;->TYPE:Ljava/lang/Class;" => "B",
        "Ljava/lang/Character;->TYPE:Ljava/lang/Class;" => "C",
        "Ljava/lang/Short;->TYPE:Ljava/lang/Class;" => "S",
        "Ljava/lang/Integer;->TYPE:Ljava/lang/Class;" => "I",
        "Ljava/lang/Long;->TYPE:Ljava/lang/Class;" => "J",
        "Ljava/lang/Float;->TYPE:Ljava/lang/Class;" => "F",
        "Ljava/lang/Double;->TYPE:Ljava/lang/Class;" => "D",
        "Ljava/lang/Void;->TYPE:Ljava/lang/Class;" => "V",
        _ => return None,
    };
    Some(alloc_value(Object {
        class: "Ljava/lang/Class;".into(),
        string: Some(desc.to_string()),
        ..Default::default()
    }))
}

fn alloc_value(obj: Object) -> Value {
    Value::Object(Rc::new(RefCell::new(obj)))
}

fn class_desc_arg(args: &[Value]) -> VRes<String> {
    match args.first() {
        Some(Value::Object(o)) => Ok(o.borrow().string.clone().unwrap_or_default()),
        _ => Err(Fault::Exc(alloc_value(Object {
            class: "Ljava/lang/NullPointerException;".into(),
            ..Default::default()
        }))),
    }
}

// `Array.newInstance(componentClass, dims...)`: `componentClass` is the
// element type of the innermost dimension (e.g. `I` for `new int[2][3]`), and
// one `[` is prepended per requested dimension.
fn array_descriptor_for(base: &str, dims: usize) -> String {
    format!("{}{}", "[".repeat(dims), base)
}

fn build_array(desc: &str, dims: &[i32]) -> VRes<Value> {
    let len = dims.first().copied().unwrap_or(0).max(0) as usize;
    let elem_desc = desc.strip_prefix('[').unwrap_or(desc);
    let nested = dims.len() > 1;
    let fill = default_value(elem_desc);
    let mut items = Vec::with_capacity(len);
    for _ in 0..len {
        items.push(if nested {
            build_array(elem_desc, &dims[1..])?
        } else {
            fill.clone()
        });
    }
    Ok(alloc_value(Object {
        class: desc.to_string(),
        array: Some(items),
        ..Default::default()
    }))
}

fn default_value(desc: &str) -> Value {
    match desc.as_bytes().first() {
        Some(b'L') | Some(b'[') => Value::Null,
        Some(b'J') => Value::Long(0),
        Some(b'F') => Value::Float(0.0),
        Some(b'D') => Value::Double(0.0),
        _ => Value::Int(0),
    }
}

fn primitive_name(desc: &str) -> Option<&'static str> {
    match desc {
        "V" => Some("void"),
        "Z" => Some("boolean"),
        "B" => Some("byte"),
        "S" => Some("short"),
        "C" => Some("char"),
        "I" => Some("int"),
        "J" => Some("long"),
        "F" => Some("float"),
        "D" => Some("double"),
        _ => None,
    }
}

fn class_name_of(desc: &str) -> String {
    let dims = desc.bytes().take_while(|&b| b == b'[').count();
    let base_desc = &desc[dims..];
    if dims > 0 {
        let base = if let Some(inner) = base_desc
            .strip_prefix('L')
            .and_then(|t| t.strip_suffix(';'))
        {
            format!("L{};", inner.replace('/', "."))
        } else {
            base_desc.to_string()
        };
        return format!("{}{}", "[".repeat(dims), base);
    }
    if let Some(inner) = base_desc
        .strip_prefix('L')
        .and_then(|t| t.strip_suffix(';'))
    {
        inner.replace('/', ".")
    } else if let Some(p) = primitive_name(base_desc) {
        p.to_string()
    } else {
        base_desc.replace('/', ".")
    }
}

fn class_simple_name_of(desc: &str) -> String {
    let dims = desc.bytes().take_while(|&b| b == b'[').count();
    let base_desc = &desc[dims..];
    let base = if let Some(inner) = base_desc
        .strip_prefix('L')
        .and_then(|t| t.strip_suffix(';'))
    {
        let simple = inner.rsplit('/').next().unwrap_or(inner);
        match simple.rfind('$') {
            Some(pos) => {
                let tail = &simple[pos + 1..];
                let digits = tail.bytes().take_while(|b| b.is_ascii_digit()).count();
                if digits == tail.len() {
                    String::new()
                } else {
                    tail[digits..].to_string()
                }
            }
            None => simple.to_string(),
        }
    } else if let Some(p) = primitive_name(base_desc) {
        p.to_string()
    } else {
        base_desc.rsplit('/').next().unwrap_or(base_desc).to_string()
    };
    format!("{}{}", base, "[]".repeat(dims))
}

fn is_null_arg(args: &[Value], i: usize) -> bool {
    matches!(args.get(i), None | Some(Value::Null) | Some(Value::Int(0)))
}

fn identity_hash(ptr: usize) -> i32 {
    let mut z = (ptr as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z ^= z >> 30;
    z = z.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z ^= z >> 27;
    z = z.wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let h = ((z ^ (z >> 32)) as u32) & 0x7fff_ffff;
    if h == 0 {
        1
    } else {
        h as i32
    }
}

fn shared_object(
    slot: &'static std::thread::LocalKey<RefCell<Option<Value>>>,
    class: &str,
) -> Value {
    slot.with(|cell| {
        let mut b = cell.borrow_mut();
        if b.is_none() {
            *b = Some(alloc_value(Object {
                class: class.to_string(),
                ..Default::default()
            }));
        }
        b.as_ref().unwrap().clone()
    })
}

fn system_property(name: &str) -> Option<String> {
    let value = match name {
        "java.version" | "java.specification.version" => "17".to_string(),
        "java.vendor" => "Minidex".to_string(),
        "java.vendor.url" => "https://minidex.invalid".to_string(),
        "java.vm.name" => "minidex".to_string(),
        "java.vm.vendor" => "Minidex".to_string(),
        "java.vm.version" | "java.runtime.version" | "os.version" => "0".to_string(),
        "java.runtime.name" => "minidex-runtime".to_string(),
        "os.name" => std::env::consts::OS.to_string(),
        "os.arch" => std::env::consts::ARCH.to_string(),
        "file.separator" => std::path::MAIN_SEPARATOR.to_string(),
        "path.separator" => {
            if cfg!(windows) {
                ";".to_string()
            } else {
                ":".to_string()
            }
        }
        "line.separator" => "\n".to_string(),
        "file.encoding" | "sun.jnu.encoding" => "UTF-8".to_string(),
        "user.dir" | "java.class.path" => std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| ".".to_string()),
        "user.home" => std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string()),
        "user.name" => std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "user".to_string()),
        "java.io.tmpdir" => std::env::temp_dir().to_string_lossy().into_owned(),
        "java.home" => std::env::var("JAVA_HOME").unwrap_or_default(),
        "java.library.path" => String::new(),
        "java.awt.headless" => "true".to_string(),
        "sun.arch.data.model" => usize::BITS.to_string(),
        _ => return None,
    };
    Some(value)
}

fn arg_int(args: &[Value], i: usize) -> Option<i32> {
    match args.get(i)? {
        Value::Int(v) => Some(*v),
        Value::Long(v) => Some(*v as i32),
        Value::Float(f) => Some(*f as i32),
        Value::Double(d) => Some(*d as i32),
        _ => None,
    }
}

fn arg_long(args: &[Value], i: usize) -> Option<i64> {
    match args.get(i)? {
        Value::Long(v) => Some(*v),
        Value::Int(v) => Some(*v as i64),
        Value::Float(f) => Some(*f as i64),
        Value::Double(d) => Some(*d as i64),
        _ => None,
    }
}

// DEX wide arguments can surface as a word-padded argument list; accept
// either [J, J] or [J, word, J, word] layouts.
fn two_longs(args: &[Value]) -> (i64, i64) {
    let a = arg_long(args, 0).unwrap_or(0);
    let b = if args.len() > 2 {
        arg_long(args, 2).unwrap_or(0)
    } else {
        arg_long(args, 1).unwrap_or(0)
    };
    (a, b)
}

fn arg_float(args: &[Value], i: usize) -> Option<f32> {
    match args.get(i)? {
        Value::Float(v) => Some(*v),
        Value::Double(v) => Some(*v as f32),
        Value::Int(bits) => Some(f32::from_bits(*bits as u32)),
        _ => None,
    }
}

fn arg_double(args: &[Value], i: usize) -> Option<f64> {
    match args.get(i)? {
        Value::Double(v) => Some(*v),
        Value::Float(v) => Some(*v as f64),
        Value::Long(bits) => Some(f64::from_bits(*bits as u64)),
        Value::Int(bits) => Some(f32::from_bits(*bits as u32) as f64),
        _ => None,
    }
}

fn arg_text(vm: &Vm, args: &[Value], i: usize) -> String {
    args.get(i).map(|v| vm.value_text(v)).unwrap_or_default()
}

fn arg_char_array(args: &[Value], i: usize) -> VRes<Vec<u16>> {
    match args.get(i) {
        Some(Value::Object(o)) => match &o.borrow().array {
            Some(arr) => Ok(arr
                .iter()
                .map(|v| match v {
                    Value::Int(n) => *n as u16,
                    _ => 0,
                })
                .collect()),
            None => Err(Fault::Err("expected char array".into())),
        },
        Some(Value::Null) | Some(Value::Int(0)) | None => Err(Fault::Exc(alloc_value(Object {
            class: "Ljava/lang/NullPointerException;".into(),
            ..Default::default()
        }))),
        _ => Err(Fault::Err("expected char array".into())),
    }
}

fn builder_text(args: &[Value]) -> VRes<String> {
    match args.first() {
        Some(Value::Object(o)) => Ok(o.borrow().string.clone().unwrap_or_default()),
        _ => Err(Fault::Err("StringBuilder call without receiver".into())),
    }
}

fn string_subsequence(vm: &Vm, s: &str, args: &[Value]) -> VRes<Value> {
    let start = arg_int(args, 1).unwrap_or(0);
    let end = arg_int(args, 2).unwrap_or(0);
    let units: Vec<u16> = s.encode_utf16().collect();
    if start < 0 || end < 0 || start > end || end as usize > units.len() {
        return Err(vm.make_exception(STRING_INDEX_OOB));
    }
    Ok(vm.make_string(String::from_utf16_lossy(
        &units[start as usize..end as usize],
    )))
}

fn clone_native(args: &[Value]) -> VRes<Option<Option<Value>>> {
    let src = match args.first() {
        Some(Value::Object(o)) => o.clone(),
        _ => return Err(Fault::Exc(alloc_value(Object {
            class: "Ljava/lang/NullPointerException;".into(),
            ..Default::default()
        }))),
    };
    let mut copy = src.borrow().clone();
    copy.monitor_owner = None;
    Ok(Some(Some(alloc_value(copy))))
}

fn builder_set(args: &[Value], s: String) -> VRes<()> {
    match args.first() {
        Some(Value::Object(o)) => {
            o.borrow_mut().string = Some(s);
            Ok(())
        }
        _ => Err(Fault::Err("StringBuilder call without receiver".into())),
    }
}

fn parse_radix(s: &str, radix: u32) -> Option<i64> {
    if !(2..=36).contains(&radix) {
        return None;
    }
    let chars: Vec<char> = s.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let mut idx = 0;
    let mut neg = false;
    if chars[0] == '-' {
        neg = true;
        idx = 1;
    } else if chars[0] == '+' {
        idx = 1;
    }
    if idx >= chars.len() {
        return None;
    }
    let limit: i128 = if neg {
        i64::MAX as i128 + 1
    } else {
        i64::MAX as i128
    };
    let mut acc: i128 = 0;
    for ch in &chars[idx..] {
        let d = char_digit(*ch, radix)?;
        acc = acc * radix as i128 + d as i128;
        if acc > limit {
            return None;
        }
    }
    let v = if neg { -acc } else { acc };
    Some(v as i64)
}

fn char_digit(c: char, radix: u32) -> Option<u32> {
    let d = if c.is_ascii_digit() {
        c as u32 - '0' as u32
    } else if c.is_ascii_lowercase() {
        c as u32 - 'a' as u32 + 10
    } else if c.is_ascii_uppercase() {
        c as u32 - 'A' as u32 + 10
    } else {
        unicode_digit_value(c)?
    };
    if d < radix {
        Some(d)
    } else {
        None
    }
}

fn is_digit_code(c: i32) -> bool {
    u32::try_from(c)
        .ok()
        .and_then(char::from_u32)
        .map(|ch| unicode_digit_value(ch).is_some())
        .unwrap_or(false)
}

fn unicode_digit_value(c: char) -> Option<u32> {
    const ND: &[(u32, u32)] = &[
        (0x0030, 0x0039),
        (0x0660, 0x0669),
        (0x06F0, 0x06F9),
        (0x07C0, 0x07C9),
        (0x0966, 0x096F),
        (0x09E6, 0x09EF),
        (0x0A66, 0x0A6F),
        (0x0AE6, 0x0AEF),
        (0x0B66, 0x0B6F),
        (0x0BE6, 0x0BEF),
        (0x0C66, 0x0C6F),
        (0x0CE6, 0x0CEF),
        (0x0D66, 0x0D6F),
        (0x0DE6, 0x0DEF),
        (0x0E50, 0x0E59),
        (0x0ED0, 0x0ED9),
        (0x0F20, 0x0F29),
        (0x1040, 0x1049),
        (0x1090, 0x1099),
        (0x17E0, 0x17E9),
        (0x1810, 0x1819),
        (0x1946, 0x194F),
        (0x19D0, 0x19D9),
        (0x1A80, 0x1A89),
        (0x1A90, 0x1A99),
        (0x1B50, 0x1B59),
        (0x1BB0, 0x1BB9),
        (0x1C40, 0x1C49),
        (0x1C50, 0x1C59),
        (0xA620, 0xA629),
        (0xA8D0, 0xA8D9),
        (0xA900, 0xA909),
        (0xA9D0, 0xA9D9),
        (0xA9F0, 0xA9F9),
        (0xAA50, 0xAA59),
        (0xFF10, 0xFF19),
        (0x104A0, 0x104A9),
        (0x11066, 0x1106F),
        (0x110F0, 0x110F9),
        (0x11136, 0x1113F),
        (0x111D0, 0x111D9),
        (0x112F0, 0x112F9),
        (0x11450, 0x11459),
        (0x114D0, 0x114D9),
        (0x11650, 0x11659),
        (0x116C0, 0x116C9),
        (0x11730, 0x11739),
        (0x118E0, 0x118E9),
        (0x11950, 0x11959),
        (0x11C50, 0x11C59),
        (0x11D50, 0x11D59),
        (0x16A60, 0x16A69),
        (0x16B50, 0x16B59),
        (0x1D7CE, 0x1D7D7),
        (0x1D7D8, 0x1D7E1),
        (0x1D7E2, 0x1D7EB),
        (0x1D7EC, 0x1D7F5),
        (0x1D7F6, 0x1D7FF),
        (0x1E140, 0x1E149),
        (0x1E2F0, 0x1E2F9),
    ];
    let u = c as u32;
    ND.iter()
        .find(|(a, b)| u >= *a && u <= *b)
        .map(|(a, _)| u - a)
}

fn unit_needle(ch: i32) -> Vec<u16> {
    if !(0..=0x10FFFF).contains(&ch) {
        return Vec::new();
    }
    let code = ch as u32;
    if code <= 0xFFFF {
        vec![code as u16]
    } else {
        let c = code - 0x10000;
        let high = 0xD800 + ((c >> 10) & 0x3FF);
        let low = 0xDC00 + (c & 0x3FF);
        vec![high as u16, low as u16]
    }
}

fn find_unit(units: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.is_empty() || needle.len() > units.len() || from > units.len() - needle.len() {
        return None;
    }
    (from..=units.len() - needle.len()).find(|&i| units[i..i + needle.len()] == needle[..])
}

fn java_float_repr(negative: bool, sci: String) -> String {
    let (mant, exp) = match sci.split_once('e') {
        Some((m, e)) => (m, e.parse::<i32>().unwrap_or(0)),
        None => (sci.as_str(), 0),
    };
    let digits_full: String = mant.chars().filter(|c| *c != '.').collect();
    let trimmed = digits_full.trim_end_matches('0');
    let digits = if trimmed.is_empty() { "0" } else { trimmed };
    let in_plain_range = (-3..=6).contains(&exp);
    let body = if in_plain_range {
        if exp >= 0 {
            let ip = (exp + 1) as usize;
            if digits.len() <= ip {
                format!("{}{}.0", digits, "0".repeat(ip - digits.len()))
            } else {
                format!("{}.{}", &digits[..ip], &digits[ip..])
            }
        } else {
            format!("0.{}{}", "0".repeat((-exp - 1) as usize), digits)
        }
    } else {
        let frac = if digits.len() > 1 { &digits[1..] } else { "0" };
        format!("{}.{}E{}", &digits[..1], frac, exp)
    };
    if negative {
        format!("-{body}")
    } else {
        body
    }
}

fn float_to_java_string_f32(f: f32) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if f == 0.0 {
        return if f.is_sign_negative() { "-0.0" } else { "0.0" }.into();
    }
    java_float_repr(f < 0.0, format!("{:e}", f.abs()))
}

fn float_to_java_string(d: f64) -> String {
    if d.is_nan() {
        return "NaN".into();
    }
    if d.is_infinite() {
        return if d > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if d == 0.0 {
        return if d.is_sign_negative() { "-0.0" } else { "0.0" }.into();
    }
    java_float_repr(d < 0.0, format!("{:e}", d.abs()))
}

fn box_i32(v: Option<&Value>) -> i32 {
    match unbox(v) {
        Value::Int(i) => i,
        Value::Long(l) => l as i32,
        Value::Float(f) => f as i32,
        Value::Double(d) => d as i32,
        _ => 0,
    }
}

fn box_i64(v: Option<&Value>) -> i64 {
    match unbox(v) {
        Value::Int(i) => i as i64,
        Value::Long(l) => l,
        Value::Float(f) => f as i64,
        Value::Double(d) => d as i64,
        _ => 0,
    }
}

fn box_f32(v: Option<&Value>) -> f32 {
    match unbox(v) {
        Value::Float(f) => f,
        Value::Double(d) => d as f32,
        Value::Int(i) => i as f32,
        Value::Long(l) => l as f32,
        _ => 0.0,
    }
}

fn box_f64(v: Option<&Value>) -> f64 {
    match unbox(v) {
        Value::Double(d) => d,
        Value::Float(f) => f as f64,
        Value::Int(i) => i as f64,
        Value::Long(l) => l as f64,
        _ => 0.0,
    }
}

fn compare_i32(a: i32, b: i32) -> i32 {
    match a.cmp(&b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

fn f32_bits(f: f32) -> u32 {
    if f.is_nan() {
        0x7fc0_0000
    } else {
        f.to_bits()
    }
}

fn f64_bits(d: f64) -> u64 {
    if d.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        d.to_bits()
    }
}

fn compare_f32(a: f32, b: f32) -> i32 {
    if a < b {
        return -1;
    }
    if a > b {
        return 1;
    }
    compare_i32(f32_bits(a) as i32, f32_bits(b) as i32)
}

fn compare_f64(a: f64, b: f64) -> i32 {
    if a < b {
        return -1;
    }
    if a > b {
        return 1;
    }
    match (f64_bits(a) as i64).cmp(&(f64_bits(b) as i64)) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

fn is_wrapper_arg(v: Option<&Value>, class: &str) -> bool {
    match v {
        Some(Value::Object(o)) => o.borrow().class == class,
        _ => false,
    }
}

fn require_wrapper_arg(args: &[Value], index: usize, class: &str, vm: &Vm) -> VRes<()> {
    match args.get(index) {
        Some(Value::Object(o)) if o.borrow().class == class => Ok(()),
        Some(Value::Null) | Some(Value::Int(0)) | None => {
            Err(vm.make_exception("Ljava/lang/NullPointerException;"))
        }
        _ => Err(vm.make_exception("Ljava/lang/ClassCastException;")),
    }
}

enum JavaFloatInput {
    Nan,
    Infinity(bool),
    Decimal(String),
}

fn parse_hex_float(body: &str) -> Option<f64> {
    let (mant, exp_part) = match body.find(['p', 'P']) {
        Some(i) => (&body[..i], Some(&body[i + 1..])),
        None => (body, None),
    };
    let exp: i32 = match exp_part {
        Some(e) => {
            let e = e.strip_prefix('+').unwrap_or(e);
            let (sign, digits) = match e.strip_prefix('-') {
                Some(rest) => (-1i32, rest),
                None => (1i32, e),
            };
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            sign * digits.parse::<i32>().ok()?
        }
        None => 0,
    };
    let mut value = 0.0f64;
    let mut frac_bits = 0i32;
    let mut seen_dot = false;
    let mut seen_digit = false;
    for ch in mant.chars() {
        if ch == '.' {
            if seen_dot {
                return None;
            }
            seen_dot = true;
            continue;
        }
        let d = ch.to_digit(16)?;
        seen_digit = true;
        value = value * 16.0 + d as f64;
        if seen_dot {
            frac_bits += 4;
        }
    }
    if !seen_digit {
        return None;
    }
    Some(value * 2f64.powi(exp.wrapping_sub(frac_bits)))
}

fn java_float_input(s: &str) -> Option<JavaFloatInput> {
    let mut t = s.trim_matches(|c: char| (c as u32) <= 0x20);
    if t.is_empty() {
        return None;
    }
    if let Some(stripped) = t
        .strip_suffix('f')
        .or_else(|| t.strip_suffix('F'))
        .or_else(|| t.strip_suffix('d'))
        .or_else(|| t.strip_suffix('D'))
    {
        t = stripped;
    }
    let (neg, body) = match t.as_bytes().first() {
        Some(b'+') => (false, &t[1..]),
        Some(b'-') => (true, &t[1..]),
        _ => (false, t),
    };
    if body.is_empty() {
        return None;
    }
    if body == "NaN" {
        return Some(JavaFloatInput::Nan);
    }
    if body == "Infinity" {
        return Some(JavaFloatInput::Infinity(neg));
    }
    if let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        let value = parse_hex_float(hex)?;
        let signed = if neg { -value } else { value };
        if signed.is_infinite() {
            return Some(JavaFloatInput::Infinity(signed < 0.0));
        }
        return Some(JavaFloatInput::Decimal(format!("{:e}", signed)));
    }
    let bytes = body.as_bytes();
    let mut i = 0usize;
    let mut seen_digit = false;
    let mut seen_dot = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() {
            seen_digit = true;
            i += 1;
        } else if b == b'.' {
            if seen_dot {
                return None;
            }
            seen_dot = true;
            i += 1;
        } else {
            break;
        }
    }
    if !seen_digit {
        return None;
    }
    if i < bytes.len() {
        if bytes[i] != b'e' && bytes[i] != b'E' {
            return None;
        }
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == start || i != bytes.len() {
            return None;
        }
    }
    let normalized = if neg { format!("-{body}") } else { body.to_string() };
    Some(JavaFloatInput::Decimal(normalized))
}

fn parse_java_f32(s: &str) -> Option<f32> {
    match java_float_input(s)? {
        JavaFloatInput::Nan => Some(f32::NAN),
        JavaFloatInput::Infinity(neg) => Some(if neg { f32::NEG_INFINITY } else { f32::INFINITY }),
        JavaFloatInput::Decimal(t) => t.parse::<f32>().ok(),
    }
}

fn parse_java_f64(s: &str) -> Option<f64> {
    match java_float_input(s)? {
        JavaFloatInput::Nan => Some(f64::NAN),
        JavaFloatInput::Infinity(neg) => Some(if neg { f64::NEG_INFINITY } else { f64::INFINITY }),
        JavaFloatInput::Decimal(t) => t.parse::<f64>().ok(),
    }
}

fn array_class_name(desc: &str) -> String {
    desc.replace('/', ".")
}

fn try_array_native(vm: &Vm, key: &str, args: &[Value]) -> VRes<Option<Value>> {
    let rest = match key.split_once("->") {
        Some((_, r)) => r,
        None => return Ok(None),
    };
    match rest {
        "toString()Ljava/lang/String;" => {
            if let Some(Value::Object(o)) = args.first() {
                let ob = o.borrow();
                let h = Rc::as_ptr(o) as usize as u32;
                return Ok(Some(vm.make_string(format!(
                    "{}@{:x}",
                    array_class_name(&ob.class),
                    h
                ))));
            }
            Ok(Some(vm.make_string("null".into())))
        }
        "hashCode()I" => {
            let h = match args.first() {
                Some(Value::Object(o)) => Rc::as_ptr(o) as usize as i32,
                _ => 0,
            };
            Ok(Some(Value::Int(h)))
        }
        "equals(Ljava/lang/Object;)Z" => {
            let same = match (args.first(), args.get(1)) {
                (Some(Value::Object(a)), Some(Value::Object(b))) => Rc::ptr_eq(a, b),
                _ => false,
            };
            Ok(Some(Value::Int(same as i32)))
        }
        _ => Ok(None),
    }
}
fn unbox(v: Option<&Value>) -> Value {
    if let Some(Value::Object(o)) = v {
        let ob = o.borrow();
        if ob.string.is_none() && ob.array.is_none() {
            if let Some(inner) = ob.fields.get("value") {
                return inner.clone();
            }
        }
    }
    v.cloned().unwrap_or(Value::Null)
}

fn format_arg_array(args: &[Value], i: usize) -> Vec<Value> {
    match args.get(i) {
        Some(Value::Object(o)) => match &o.borrow().array {
            Some(a) => a.clone(),
            None => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn value_as_i64(v: &Value) -> Option<i64> {
    match unbox(Some(v)) {
        Value::Int(i) => Some(i as i64),
        Value::Long(l) => Some(l),
        Value::Float(f) => Some(f as i64),
        Value::Double(d) => Some(d as i64),
        _ => None,
    }
}

fn value_as_f64(v: &Value) -> f64 {
    match unbox(Some(v)) {
        Value::Int(i) => i as f64,
        Value::Long(l) => l as f64,
        Value::Float(f) => f as f64,
        Value::Double(d) => d,
        _ => 0.0,
    }
}

fn is_boxed_wrapper(v: &Value) -> bool {
    match v {
        Value::Object(o) => matches!(
            o.borrow().class.as_str(),
            "Ljava/lang/Boolean;"
                | "Ljava/lang/Byte;"
                | "Ljava/lang/Character;"
                | "Ljava/lang/Short;"
                | "Ljava/lang/Integer;"
                | "Ljava/lang/Long;"
                | "Ljava/lang/Float;"
                | "Ljava/lang/Double;"
        ),
        _ => false,
    }
}

fn format_value_text(vm: &mut Vm, v: &Value) -> String {
    // The VM represents a null reference in an Object[] as Int(0); object
    // arguments that reach %s are boxed wrapper instances, never raw ints.
    if let Value::Int(0) = v {
        return "null".to_string();
    }
    let u = if is_boxed_wrapper(v) {
        unbox(Some(v))
    } else {
        v.clone()
    };
    vm.object_to_string(&u)
}

fn java_round_d(d: f64) -> i64 {
    if d.is_nan() {
        return 0;
    }
    if d >= 9_223_372_036_854_775_807.0 {
        return i64::MAX;
    }
    if d <= -9_223_372_036_854_775_808.0 {
        return i64::MIN;
    }
    (d + 0.5).floor() as i64
}

fn java_round_f(f: f32) -> i32 {
    if f.is_nan() {
        return 0;
    }
    if f >= i32::MAX as f32 {
        return i32::MAX;
    }
    if f <= i32::MIN as f32 {
        return i32::MIN;
    }
    (f + 0.5).floor() as i32
}

fn two_doubles(args: &[Value]) -> (f64, f64) {
    let a = arg_double(args, 0).unwrap_or(0.0);
    let b = if args.len() > 2 {
        arg_double(args, 2).unwrap_or(0.0)
    } else {
        arg_double(args, 1).unwrap_or(0.0)
    };
    (a, b)
}

fn two_floats(args: &[Value]) -> (f32, f32) {
    let a = arg_float(args, 0).unwrap_or(0.0);
    let b = if args.len() > 2 {
        arg_float(args, 2).unwrap_or(0.0)
    } else {
        arg_float(args, 1).unwrap_or(0.0)
    };
    (a, b)
}

fn java_min_d(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else if a < b {
        a
    } else {
        b
    }
}

fn java_max_d(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_positive() || b.is_sign_positive() {
            0.0
        } else {
            -0.0
        }
    } else if a > b {
        a
    } else {
        b
    }
}

fn java_min_f(a: f32, b: f32) -> f32 {
    java_min_d(a as f64, b as f64) as f32
}

fn java_max_f(a: f32, b: f32) -> f32 {
    java_max_d(a as f64, b as f64) as f32
}

fn floor_mod_i32(x: i32, y: i32) -> i32 {
    let m = x.wrapping_rem(y);
    if m != 0 && (x ^ y) < 0 {
        m.wrapping_add(y)
    } else {
        m
    }
}

fn floor_div_i32(x: i32, y: i32) -> i32 {
    if x == i32::MIN && y == -1 {
        return i32::MIN;
    }
    let r = x / y;
    if (x ^ y) < 0 && r.wrapping_mul(y) != x {
        r - 1
    } else {
        r
    }
}

fn floor_mod_i64(x: i64, y: i64) -> i64 {
    let m = x.wrapping_rem(y);
    if m != 0 && (x ^ y) < 0 {
        m.wrapping_add(y)
    } else {
        m
    }
}

fn floor_div_i64(x: i64, y: i64) -> i64 {
    if x == i64::MIN && y == -1 {
        return i64::MIN;
    }
    let r = x / y;
    if (x ^ y) < 0 && r.wrapping_mul(y) != x {
        r - 1
    } else {
        r
    }
}

fn java_rint(d: f64) -> f64 {
    if !d.is_finite() || d == 0.0 {
        return d;
    }
    let r = d.round_ties_even();
    if r == 0.0 && d.is_sign_negative() {
        -0.0
    } else {
        r
    }
}

fn fold_case_unit(u: u16) -> u16 {
    let Some(ch) = char::from_u32(u as u32) else {
        return u;
    };
    let mut up = ch.to_uppercase();
    let upper = match (up.next(), up.next()) {
        (Some(c), None) => c,
        _ => ch,
    };
    let mut low = upper.to_lowercase();
    match (low.next(), low.next()) {
        (Some(c), None) if (c as u32) <= 0xFFFF => c as u16,
        _ if (upper as u32) <= 0xFFFF => upper as u16,
        _ => u,
    }
}

fn compare_units(a: &[u16], b: &[u16], ignore_case: bool) -> i32 {
    let n = a.len().min(b.len());
    for i in 0..n {
        let (x, y) = if ignore_case {
            (fold_case_unit(a[i]), fold_case_unit(b[i]))
        } else {
            (a[i], b[i])
        };
        if x != y {
            return x as i32 - y as i32;
        }
    }
    a.len() as i32 - b.len() as i32
}

fn units_region_matches(
    this: &[u16],
    toffset: i32,
    other: &[u16],
    ooffset: i32,
    len: i32,
    ignore_case: bool,
) -> bool {
    if toffset < 0 || ooffset < 0 || len < 0 {
        return false;
    }
    let (t, o, l) = (toffset as usize, ooffset as usize, len as usize);
    if t + l > this.len() || o + l > other.len() {
        return false;
    }
    (0..l).all(|i| {
        let (x, y) = (this[t + i], other[o + i]);
        x == y || (ignore_case && fold_case_unit(x) == fold_case_unit(y))
    })
}

fn char_is_whitespace(code: i32) -> bool {
    let u = match u32::try_from(code) {
        Ok(u) => u,
        Err(_) => return false,
    };
    matches!(
        u,
        0x09..=0x0D
            | 0x1C..=0x1F
            | 0x20
            | 0x1680
            | 0x2000..=0x2006
            | 0x2008..=0x200A
            | 0x2028
            | 0x2029
            | 0x205F
            | 0x3000
    )
}

fn char_numeric_value(code: i32) -> i32 {
    let ch = match u32::try_from(code).ok().and_then(char::from_u32) {
        Some(ch) => ch,
        None => return -1,
    };
    if let Some(d) = unicode_digit_value(ch) {
        return d as i32;
    }
    match ch {
        'a'..='z' => ch as i32 - 'a' as i32 + 10,
        'A'..='Z' => ch as i32 - 'A' as i32 + 10,
        _ => -1,
    }
}

fn ascii_simple_case(code: u32, upper: bool) -> i32 {
    let ch = match char::from_u32(code) {
        Some(c) => c,
        None => return code as i32,
    };
    let mapped = if upper {
        let mut it = ch.to_uppercase();
        match (it.next(), it.next()) {
            (Some(u), None) => u,
            _ => ch,
        }
    } else {
        let mut it = ch.to_lowercase();
        match (it.next(), it.next()) {
            (Some(u), None) => u,
            _ => ch,
        }
    };
    let u = mapped as u32;
    if u <= 0xFFFF {
        u as i32
    } else {
        code as i32
    }
}

fn int_to_string_radix(v: i32, radix: i32) -> String {
    let radix = if (2..=36).contains(&radix) { radix } else { 10 };
    if radix == 10 {
        return v.to_string();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let neg = v < 0;
    let mut n = (v as i64).abs();
    let r = radix as i64;
    let mut buf: Vec<u8> = Vec::new();
    if n == 0 {
        buf.push(b'0');
    }
    while n > 0 {
        buf.push(digits[(n % r) as usize]);
        n /= r;
    }
    if neg {
        buf.push(b'-');
    }
    buf.reverse();
    String::from_utf8(buf).unwrap_or_default()
}

fn decode_int(s: &str) -> Option<i32> {
    if s.is_empty() {
        return None;
    }
    let mut neg = false;
    let mut idx = 0usize;
    let bytes = s.as_bytes();
    if bytes[0] == b'-' {
        neg = true;
        idx = 1;
    } else if bytes[0] == b'+' {
        idx = 1;
    }
    let rest = &s[idx..];
    let (radix, body) = if rest.len() > 2
        && (rest.starts_with("0x") || rest.starts_with("0X"))
    {
        (16u32, &rest[2..])
    } else if let Some(b) = rest.strip_prefix('#') {
        (16u32, b)
    } else if rest.len() > 1 && rest.starts_with('0') {
        (8u32, rest)
    } else {
        (10u32, rest)
    };
    let parsed = parse_radix(body, radix)?;
    let signed = if neg { -parsed } else { parsed };
    i32::try_from(signed).ok()
}

struct FmtSpec {
    left: bool,
    zero: bool,
    plus: bool,
    space: bool,
    width: usize,
    prec: Option<usize>,
}

fn pad_text(text: &str, width: usize, left: bool) -> String {
    let n = text.chars().count();
    if n >= width {
        return text.to_string();
    }
    let pad = " ".repeat(width - n);
    if left {
        format!("{text}{pad}")
    } else {
        format!("{pad}{text}")
    }
}

fn pad_number(sign: &str, body: &str, spec: &FmtSpec) -> String {
    let len = sign.len() + body.len();
    if len >= spec.width {
        return format!("{sign}{body}");
    }
    let pad = spec.width - len;
    if spec.left {
        format!("{sign}{body}{}", " ".repeat(pad))
    } else if spec.zero {
        format!("{sign}{}{body}", "0".repeat(pad))
    } else {
        format!("{}{sign}{body}", " ".repeat(pad))
    }
}

fn java_format(vm: &mut Vm, fmt: &str, vals: &[Value]) -> VRes<String> {
    let chars: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut ai = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c != '%' {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        if i >= chars.len() {
            out.push('%');
            break;
        }
        if chars[i] == '%' {
            out.push('%');
            i += 1;
            continue;
        }
        if chars[i] == 'n' {
            out.push('\n');
            i += 1;
            continue;
        }
        let mut spec = FmtSpec {
            left: false,
            zero: false,
            plus: false,
            space: false,
            width: 0,
            prec: None,
        };
        loop {
            match chars.get(i) {
                Some('-') => {
                    spec.left = true;
                    i += 1;
                }
                Some('0') => {
                    spec.zero = true;
                    i += 1;
                }
                Some('+') => {
                    spec.plus = true;
                    i += 1;
                }
                Some(' ') => {
                    spec.space = true;
                    i += 1;
                }
                Some('#') | Some(',') | Some('(') => {
                    i += 1;
                }
                _ => break,
            }
        }
        while let Some(ch) = chars.get(i) {
            if let Some(d) = ch.to_digit(10) {
                spec.width = spec.width * 10 + d as usize;
                i += 1;
            } else {
                break;
            }
        }
        if chars.get(i) == Some(&'.') {
            i += 1;
            let mut p = 0usize;
            while let Some(ch) = chars.get(i) {
                if let Some(d) = ch.to_digit(10) {
                    p = p * 10 + d as usize;
                    i += 1;
                } else {
                    break;
                }
            }
            spec.prec = Some(p);
        }
        let conv = match chars.get(i) {
            Some(ch) => {
                i += 1;
                *ch
            }
            None => break,
        };
        let arg = vals.get(ai).cloned();
        ai += 1;
        let text = match conv {
            's' | 'S' => {
                let mut s = match arg.as_ref() {
                    Some(v) => format_value_text(vm, v),
                    None => "null".to_string(),
                };
                if let Some(p) = spec.prec {
                    s = s.chars().take(p).collect();
                }
                if conv == 'S' {
                    s = s.to_uppercase();
                }
                pad_text(&s, spec.width, spec.left)
            }
            'b' | 'B' => {
                let b = match arg.as_ref().map(|v| unbox(Some(v))) {
                    Some(Value::Null) | None => false,
                    Some(Value::Int(n)) => n != 0,
                    _ => true,
                };
                let s = if b { "true" } else { "false" };
                let s = if conv == 'B' { s.to_uppercase() } else { s.to_string() };
                pad_text(&s, spec.width, spec.left)
            }
            'c' | 'C' => {
                let code = arg.as_ref().and_then(value_as_i64).unwrap_or(0) as u16;
                let s = String::from_utf16_lossy(&[code]);
                let s = if conv == 'C' { s.to_uppercase() } else { s };
                pad_text(&s, spec.width, spec.left)
            }
            'd' => {
                let n = arg.as_ref().and_then(value_as_i64).unwrap_or(0);
                let sign = if n < 0 {
                    "-"
                } else if spec.plus {
                    "+"
                } else if spec.space {
                    " "
                } else {
                    ""
                };
                let body = n.unsigned_abs().to_string();
                pad_number(sign, &body, &spec)
            }
            'x' | 'X' | 'o' => {
                let body = match arg.as_ref().map(|v| unbox(Some(v))) {
                    Some(Value::Int(n)) => {
                        let u = n as u32 as u64;
                        match conv {
                            'o' => format!("{u:o}"),
                            'X' => format!("{u:X}"),
                            _ => format!("{u:x}"),
                        }
                    }
                    Some(Value::Long(l)) => {
                        let u = l as u64;
                        match conv {
                            'o' => format!("{u:o}"),
                            'X' => format!("{u:X}"),
                            _ => format!("{u:x}"),
                        }
                    }
                    _ => String::new(),
                };
                pad_number("", &body, &spec)
            }
            'f' => {
                let d = arg.as_ref().map(value_as_f64).unwrap_or(0.0);
                let p = spec.prec.unwrap_or(6);
                if d.is_nan() {
                    pad_text("NaN", spec.width, spec.left)
                } else if d.is_infinite() {
                    let s = if d < 0.0 { "-Infinity" } else { "Infinity" };
                    pad_text(s, spec.width, spec.left)
                } else {
                    let sign = if d.is_sign_negative() {
                        "-"
                    } else if spec.plus {
                        "+"
                    } else if spec.space {
                        " "
                    } else {
                        ""
                    };
                    let body = format!("{:.*}", p, d.abs());
                    pad_number(sign, &body, &spec)
                }
            }
            'e' | 'E' => {
                let d = arg.as_ref().map(value_as_f64).unwrap_or(0.0);
                let p = spec.prec.unwrap_or(6);
                if d.is_nan() {
                    pad_text("NaN", spec.width, spec.left)
                } else if d.is_infinite() {
                    let s = if d < 0.0 { "-Infinity" } else { "Infinity" };
                    pad_text(s, spec.width, spec.left)
                } else {
                    let sign = if d.is_sign_negative() {
                        "-"
                    } else if spec.plus {
                        "+"
                    } else if spec.space {
                        " "
                    } else {
                        ""
                    };
                    let raw = format!("{:.*e}", p, d.abs());
                    let body = java_exp_body(&raw, conv == 'E');
                    pad_number(sign, &body, &spec)
                }
            }
            _ => format!("%{conv}"),
        };
        out.push_str(&text);
    }
    Ok(out)
}

fn java_exp_body(raw: &str, upper: bool) -> String {
    let (mant, exp) = raw.split_once('e').unwrap_or((raw, "0"));
    let e: i32 = exp.parse().unwrap_or(0);
    let mark = if upper { 'E' } else { 'e' };
    format!("{mant}{mark}{}{:02}", if e < 0 { "-" } else { "+" }, e.abs())
}

// ---- String.split and a pragmatic regex subset ----
//
// Supported syntax: literals; `.` (any char except line terminators); `^` and
// `$` anchors; character classes `[...]` / `[^...]` with ranges and escapes;
// `\d \D \w \W \s \S`; `\t \n \r \f`; `\uXXXX`; `\Q...\E` quoting; backslash
// escaping of punctuation; groups `(...)` and `(?:...)`; alternation `|`;
// quantifiers `* + ? {n} {n,} {n,m}` with optional lazy `?`; and word
// boundaries `\b` / `\B`. Backreferences, lookaround, and possessive
// quantifiers are not supported.

#[derive(Clone)]
enum RxNode {
    Empty,
    Literal(char),
    Any,
    Class(RxClass),
    Start,
    End,
    WordBoundary(bool),
    Group(usize, Box<RxNode>),
    Seq(Vec<RxNode>),
    Alt(Vec<RxNode>),
    Rep {
        node: Box<RxNode>,
        min: usize,
        max: Option<usize>,
        greedy: bool,
    },
}

#[derive(Clone)]
struct RxClass {
    negated: bool,
    ranges: Vec<(char, char)>,
    specials: Vec<char>,
}

#[derive(Clone, Copy, Default)]
struct RxFlags {
    case_insensitive: bool,
    unicode_case: bool,
    multiline: bool,
    dotall: bool,
    comments: bool,
    literal: bool,
    unix_lines: bool,
}

impl RxFlags {
    fn from_bits(bits: i32) -> Self {
        RxFlags {
            unix_lines: bits & 0x01 != 0,
            case_insensitive: bits & 0x02 != 0,
            comments: bits & 0x04 != 0,
            multiline: bits & 0x08 != 0,
            literal: bits & 0x10 != 0,
            dotall: bits & 0x20 != 0,
            unicode_case: bits & 0x40 != 0,
        }
    }
}

fn rx_is_line_term(c: char, flags: RxFlags) -> bool {
    if flags.unix_lines {
        c == '\n'
    } else {
        matches!(c, '\n' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}')
    }
}

fn rx_is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn rx_simple_fold(c: char) -> char {
    let mut low = c.to_lowercase();
    match (low.next(), low.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

fn rx_char_eq(a: char, b: char, flags: RxFlags) -> bool {
    if a == b {
        return true;
    }
    if !flags.case_insensitive {
        return false;
    }
    if flags.unicode_case {
        rx_simple_fold(a) == rx_simple_fold(b)
    } else {
        a.is_ascii() && b.is_ascii() && a.eq_ignore_ascii_case(&b)
    }
}

fn rx_special_matches(kind: char, c: char) -> bool {
    match kind {
        'd' => c.is_ascii_digit(),
        'D' => !c.is_ascii_digit(),
        'w' => rx_is_word_char(c),
        'W' => !rx_is_word_char(c),
        's' => matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r'),
        'S' => !matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r'),
        _ => false,
    }
}

impl RxClass {
    fn matches_raw(&self, c: char) -> bool {
        self.ranges.iter().any(|&(a, b)| c >= a && c <= b)
            || self.specials.iter().any(|&k| rx_special_matches(k, c))
    }

    fn matches(&self, c: char, flags: RxFlags) -> bool {
        let mut hit = self.matches_raw(c);
        if !hit && flags.case_insensitive {
            if flags.unicode_case {
                if self.matches_raw(rx_simple_fold(c)) {
                    hit = true;
                }
            } else if c.is_ascii_alphabetic() {
                let swapped = if c.is_ascii_lowercase() {
                    c.to_ascii_uppercase()
                } else {
                    c.to_ascii_lowercase()
                };
                hit = self.matches_raw(swapped);
            }
        }
        if self.negated {
            !hit
        } else {
            hit
        }
    }
}

struct RxParser {
    chars: Vec<char>,
    pos: usize,
    groups: usize,
}

impl RxParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.chars.get(self.pos + n).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    fn parse_alt(&mut self) -> Result<RxNode, String> {
        let mut alts = vec![self.parse_seq()?];
        while self.peek() == Some('|') {
            self.next();
            alts.push(self.parse_seq()?);
        }
        Ok(if alts.len() == 1 {
            alts.pop().unwrap()
        } else {
            RxNode::Alt(alts)
        })
    }

    fn parse_seq(&mut self) -> Result<RxNode, String> {
        let mut nodes: Vec<RxNode> = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.parse_atom()?;
            let node = self.parse_quantifier(atom)?;
            nodes.push(node);
        }
        Ok(match nodes.len() {
            0 => RxNode::Empty,
            1 => nodes.pop().unwrap(),
            _ => RxNode::Seq(nodes),
        })
    }

    fn parse_quantifier(&mut self, atom: RxNode) -> Result<RxNode, String> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.next();
                (0, None)
            }
            Some('+') => {
                self.next();
                (1, None)
            }
            Some('?') => {
                self.next();
                (0, Some(1))
            }
            Some('{') => {
                let save = self.pos;
                match self.parse_brace_quantifier() {
                    Some(mm) => mm,
                    None => {
                        self.pos = save;
                        return Ok(atom);
                    }
                }
            }
            _ => return Ok(atom),
        };
        let greedy = if self.peek() == Some('?') {
            self.next();
            false
        } else {
            true
        };
        Ok(RxNode::Rep {
            node: Box::new(atom),
            min,
            max,
            greedy,
        })
    }

    fn parse_brace_quantifier(&mut self) -> Option<(usize, Option<usize>)> {
        self.next();
        let mut n1 = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                n1.push(c);
                self.next();
            } else {
                break;
            }
        }
        if n1.is_empty() {
            return None;
        }
        let min: usize = n1.parse().ok()?;
        let max = match self.peek() {
            Some('}') => {
                self.next();
                Some(min)
            }
            Some(',') => {
                self.next();
                let mut n2 = String::new();
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() {
                        n2.push(c);
                        self.next();
                    } else {
                        break;
                    }
                }
                if self.peek() != Some('}') {
                    return None;
                }
                self.next();
                if n2.is_empty() {
                    None
                } else {
                    Some(n2.parse().ok()?)
                }
            }
            _ => return None,
        };
        Some((min, max))
    }

    fn parse_atom(&mut self) -> Result<RxNode, String> {
        let c = self
            .next()
            .ok_or_else(|| "unexpected end of pattern".to_string())?;
        match c {
            '(' => {
                let capturing = if self.peek() == Some('?') {
                    if self.peek_at(1) == Some(':') {
                        self.next();
                        self.next();
                        false
                    } else {
                        return Err("unsupported group syntax".into());
                    }
                } else {
                    true
                };
                let index = if capturing {
                    self.groups += 1;
                    self.groups
                } else {
                    0
                };
                let inner = self.parse_alt()?;
                if self.next() != Some(')') {
                    return Err("unclosed group".into());
                }
                Ok(if capturing {
                    RxNode::Group(index, Box::new(inner))
                } else {
                    inner
                })
            }
            '[' => self.parse_class(),
            '.' => Ok(RxNode::Any),
            '^' => Ok(RxNode::Start),
            '$' => Ok(RxNode::End),
            '\\' => self.parse_escape_atom(),
            '*' | '+' | '?' => Err("dangling quantifier".into()),
            ')' => Err("unmatched close paren".into()),
            other => Ok(RxNode::Literal(other)),
        }
    }

    fn parse_escape_atom(&mut self) -> Result<RxNode, String> {
        let c = self
            .next()
            .ok_or_else(|| "trailing backslash".to_string())?;
        match c {
            'd' | 'D' | 'w' | 'W' | 's' | 'S' => Ok(RxNode::Class(RxClass {
                negated: false,
                ranges: Vec::new(),
                specials: vec![c],
            })),
            'b' => Ok(RxNode::WordBoundary(true)),
            'B' => Ok(RxNode::WordBoundary(false)),
            't' => Ok(RxNode::Literal('\t')),
            'n' => Ok(RxNode::Literal('\n')),
            'r' => Ok(RxNode::Literal('\r')),
            'f' => Ok(RxNode::Literal('\x0C')),
            'u' => Ok(RxNode::Literal(self.read_hex4()?)),
            'Q' => {
                let mut nodes = Vec::new();
                loop {
                    match self.next() {
                        None => break,
                        Some('\\') if self.peek() == Some('E') => {
                            self.next();
                            break;
                        }
                        Some(ch) => nodes.push(RxNode::Literal(ch)),
                    }
                }
                Ok(RxNode::Seq(nodes))
            }
            other => Ok(RxNode::Literal(other)),
        }
    }

    fn read_hex4(&mut self) -> Result<char, String> {
        let mut v = 0u32;
        for _ in 0..4 {
            let c = self
                .next()
                .ok_or_else(|| "short \\u escape".to_string())?;
            let d = c.to_digit(16).ok_or_else(|| "bad \\u escape".to_string())?;
            v = v * 16 + d;
        }
        Ok(char::from_u32(v).unwrap_or('\u{FFFD}'))
    }

    fn parse_class(&mut self) -> Result<RxNode, String> {
        let negated = if self.peek() == Some('^') {
            self.next();
            true
        } else {
            false
        };
        let mut ranges: Vec<(char, char)> = Vec::new();
        let mut specials: Vec<char> = Vec::new();
        let mut first = true;
        loop {
            let c = match self.next() {
                Some(c) => c,
                None => return Err("unterminated character class".into()),
            };
            if c == ']' && !first {
                break;
            }
            first = false;
            let lo = if c == '\\' {
                self.class_escape(&mut specials)?
            } else {
                Some(c)
            };
            let Some(lo_ch) = lo else { continue };
            if self.peek() == Some('-') && self.peek_at(1).is_some() && self.peek_at(1) != Some(']')
            {
                self.next();
                let hc = match self.next() {
                    Some('\\') => self.class_escape(&mut specials)?,
                    Some(ch) => Some(ch),
                    None => return Err("unterminated character class".into()),
                };
                match hc {
                    Some(hi_ch) => ranges.push((lo_ch, hi_ch)),
                    None => {
                        ranges.push((lo_ch, lo_ch));
                        ranges.push(('-', '-'));
                    }
                }
            } else {
                ranges.push((lo_ch, lo_ch));
            }
        }
        Ok(RxNode::Class(RxClass {
            negated,
            ranges,
            specials,
        }))
    }

    fn class_escape(&mut self, specials: &mut Vec<char>) -> Result<Option<char>, String> {
        let c = self
            .next()
            .ok_or_else(|| "trailing backslash".to_string())?;
        match c {
            'd' | 'D' | 'w' | 'W' | 's' | 'S' => {
                specials.push(c);
                Ok(None)
            }
            't' => Ok(Some('\t')),
            'n' => Ok(Some('\n')),
            'r' => Ok(Some('\r')),
            'f' => Ok(Some('\x0C')),
            'b' => Ok(Some('\x08')),
            'u' => Ok(Some(self.read_hex4()?)),
            other => Ok(Some(other)),
        }
    }
}

fn rx_preprocess(pattern: &str, flags: RxFlags) -> String {
    if !flags.comments {
        return pattern.to_string();
    }
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut in_class = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            out.push(c);
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if in_class {
            out.push(c);
            if c == ']' {
                in_class = false;
            }
            i += 1;
            continue;
        }
        match c {
            '[' => {
                in_class = true;
                out.push(c);
                i += 1;
            }
            '#' => {
                while i < chars.len() && !rx_is_line_term(chars[i], flags) {
                    i += 1;
                }
            }
            c if c.is_whitespace() => {
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

struct RxCompiled {
    root: RxNode,
    groups: usize,
    flags: RxFlags,
}

fn rx_compile(pattern: &str, flag_bits: i32) -> Result<RxCompiled, String> {
    let flags = RxFlags::from_bits(flag_bits);
    if flags.literal {
        let nodes: Vec<RxNode> = pattern.chars().map(RxNode::Literal).collect();
        return Ok(RxCompiled {
            root: RxNode::Seq(nodes),
            groups: 0,
            flags,
        });
    }
    let processed = rx_preprocess(pattern, flags);
    let mut p = RxParser {
        chars: processed.chars().collect(),
        pos: 0,
        groups: 0,
    };
    let node = p.parse_alt()?;
    if p.pos != p.chars.len() {
        return Err("trailing pattern characters".into());
    }
    Ok(RxCompiled {
        root: node,
        groups: p.groups,
        flags,
    })
}

type RxCaps = Vec<Option<(usize, usize)>>;

fn rx_match_node(
    node: &RxNode,
    input: &[char],
    pos: usize,
    flags: RxFlags,
    caps: &mut RxCaps,
    cont: &mut dyn FnMut(usize, &mut RxCaps) -> Option<usize>,
) -> Option<usize> {
    match node {
        RxNode::Empty => cont(pos, caps),
        RxNode::Literal(c) => {
            if pos < input.len() && rx_char_eq(input[pos], *c, flags) {
                cont(pos + 1, caps)
            } else {
                None
            }
        }
        RxNode::Any => {
            if pos < input.len() && (flags.dotall || !rx_is_line_term(input[pos], flags)) {
                cont(pos + 1, caps)
            } else {
                None
            }
        }
        RxNode::Class(cls) => {
            if pos < input.len() && cls.matches(input[pos], flags) {
                cont(pos + 1, caps)
            } else {
                None
            }
        }
        RxNode::Start => {
            let at_start = pos == 0
                || (flags.multiline && pos > 0 && rx_is_line_term(input[pos - 1], flags));
            if at_start {
                cont(pos, caps)
            } else {
                None
            }
        }
        RxNode::End => {
            let at_end = pos == input.len()
                || (flags.multiline && pos < input.len() && rx_is_line_term(input[pos], flags));
            if at_end {
                cont(pos, caps)
            } else {
                None
            }
        }
        RxNode::WordBoundary(neg) => {
            let before = pos > 0 && rx_is_word_char(input[pos - 1]);
            let after = pos < input.len() && rx_is_word_char(input[pos]);
            let bound = before != after;
            if bound != *neg {
                cont(pos, caps)
            } else {
                None
            }
        }
        RxNode::Group(idx, inner) => {
            let idx = *idx;
            let saved = caps.get(idx).copied().flatten();
            if idx < caps.len() {
                caps[idx] = Some((pos, pos));
            }
            let mut k = |p: usize, c: &mut RxCaps| -> Option<usize> {
                let old = if idx < c.len() { c[idx] } else { None };
                if idx < c.len() {
                    c[idx] = Some((pos, p));
                }
                let r = cont(p, c);
                if r.is_none() && idx < c.len() {
                    c[idx] = old;
                }
                r
            };
            let r = rx_match_node(inner, input, pos, flags, caps, &mut k);
            if r.is_none() && idx < caps.len() {
                caps[idx] = saved;
            }
            r
        }
        RxNode::Seq(nodes) => rx_match_seq(nodes, input, pos, flags, caps, cont),
        RxNode::Alt(alts) => {
            for alt in alts {
                let saved = caps.clone();
                if let Some(r) = rx_match_node(alt, input, pos, flags, caps, cont) {
                    return Some(r);
                }
                *caps = saved;
            }
            None
        }
        RxNode::Rep {
            node,
            min,
            max,
            greedy,
        } => rx_match_rep(node, *min, *max, *greedy, input, pos, flags, 0, caps, cont),
    }
}

fn rx_match_seq(
    nodes: &[RxNode],
    input: &[char],
    pos: usize,
    flags: RxFlags,
    caps: &mut RxCaps,
    cont: &mut dyn FnMut(usize, &mut RxCaps) -> Option<usize>,
) -> Option<usize> {
    match nodes.split_first() {
        None => cont(pos, caps),
        Some((first, rest)) => {
            let mut k = |p: usize, c: &mut RxCaps| rx_match_seq(rest, input, p, flags, c, cont);
            rx_match_node(first, input, pos, flags, caps, &mut k)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn rx_match_rep(
    node: &RxNode,
    min: usize,
    max: Option<usize>,
    greedy: bool,
    input: &[char],
    pos: usize,
    flags: RxFlags,
    count: usize,
    caps: &mut RxCaps,
    cont: &mut dyn FnMut(usize, &mut RxCaps) -> Option<usize>,
) -> Option<usize> {
    if let Some(m) = max {
        if count >= m {
            return cont(pos, caps);
        }
    }
    let can_stop = count >= min;
    if greedy {
        let mut k = |p: usize, c: &mut RxCaps| {
            if p == pos && count + 1 >= min {
                cont(p, c)
            } else {
                rx_match_rep(node, min, max, greedy, input, p, flags, count + 1, c, cont)
            }
        };
        if let Some(r) = rx_match_node(node, input, pos, flags, caps, &mut k) {
            return Some(r);
        }
        if can_stop {
            cont(pos, caps)
        } else {
            None
        }
    } else {
        if can_stop {
            if let Some(r) = cont(pos, caps) {
                return Some(r);
            }
        }
        let mut k = |p: usize, c: &mut RxCaps| {
            if p == pos && count + 1 >= min {
                cont(p, c)
            } else {
                rx_match_rep(node, min, max, greedy, input, p, flags, count + 1, c, cont)
            }
        };
        rx_match_node(node, input, pos, flags, caps, &mut k)
    }
}

struct RxMatch {
    start: usize,
    end: usize,
    caps: Vec<Option<(usize, usize)>>,
}

fn rx_match_here(
    compiled: &RxCompiled,
    input: &[char],
    start: usize,
) -> Option<RxMatch> {
    if start > input.len() {
        return None;
    }
    let mut caps: RxCaps = vec![None; compiled.groups + 1];
    let mut end = |p: usize, _c: &mut RxCaps| Some(p);
    let e = rx_match_node(
        &compiled.root,
        input,
        start,
        compiled.flags,
        &mut caps,
        &mut end,
    )?;
    caps[0] = Some((start, e));
    Some(RxMatch {
        start,
        end: e,
        caps,
    })
}

fn rx_match_full(compiled: &RxCompiled, input: &[char]) -> Option<RxMatch> {
    let mut caps: RxCaps = vec![None; compiled.groups + 1];
    let mut end = |p: usize, _c: &mut RxCaps| {
        if p == input.len() {
            Some(p)
        } else {
            None
        }
    };
    let e = rx_match_node(
        &compiled.root,
        input,
        0,
        compiled.flags,
        &mut caps,
        &mut end,
    )?;
    caps[0] = Some((0, e));
    Some(RxMatch {
        start: 0,
        end: e,
        caps,
    })
}

fn rx_search(compiled: &RxCompiled, input: &[char], from: usize) -> Option<RxMatch> {
    if from > input.len() {
        return None;
    }
    let mut start = from;
    while start <= input.len() {
        if let Some(m) = rx_match_here(compiled, input, start) {
            return Some(m);
        }
        start += 1;
    }
    None
}

fn regex_split(input: &[char], compiled: &RxCompiled, limit: i32) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut index = 0usize;
    let mut search = 0usize;
    let match_limited = limit > 0;
    let limit_usize = limit.max(0) as usize;
    while let Some(rm) = rx_search(compiled, input, search) {
        let (mstart, mend) = (rm.start, rm.end);
        if !match_limited || parts.len() < limit_usize - 1 {
            if !(index == 0 && mstart == 0 && mstart == mend) {
                parts.push(input[index..mstart].iter().collect());
                index = mend;
            }
        } else if parts.len() == limit_usize - 1 {
            parts.push(input[index..].iter().collect());
            index = mend;
            break;
        }
        search = if mend == mstart { mend + 1 } else { mend };
    }
    if index == 0 {
        return vec![input.iter().collect()];
    }
    if !match_limited || parts.len() < limit_usize {
        parts.push(input[index..].iter().collect());
    }
    if limit == 0 {
        while parts.last().map(|s| s.is_empty()).unwrap_or(false) {
            parts.pop();
        }
    }
    parts
}

fn native_nullish(v: &Value) -> bool {
    matches!(v, Value::Null | Value::Int(0))
}

fn pattern_source(vm: &Vm, receiver: Option<&Value>) -> String {
    match receiver {
        Some(v) => vm.get_string_field(v, "pattern").unwrap_or_default(),
        None => String::new(),
    }
}

fn pattern_flags(vm: &Vm, receiver: &Value) -> i32 {
    match vm.get_object_field(receiver, "flags") {
        Some(Value::Int(i)) => i,
        _ => 0,
    }
}

fn pattern_group_count(vm: &Vm, receiver: &Value) -> i32 {
    match vm.get_object_field(receiver, "groupCount") {
        Some(Value::Int(i)) => i,
        _ => 0,
    }
}

fn pattern_syntax_fault(vm: &Vm, pattern: &str, reason: &str) -> Fault {
    let message = format!("{reason}: {pattern}");
    let v = alloc_value(Object {
        class: "Ljava/util/regex/PatternSyntaxException;".into(),
        ..Default::default()
    });
    let msg = vm.make_string(message);
    if let Value::Object(o) = &v {
        o.borrow_mut().fields.insert("detailMessage".into(), msg);
    }
    Fault::Exc(v)
}

fn illegal_state(vm: &Vm, message: &str) -> Fault {
    let v = alloc_value(Object {
        class: "Ljava/lang/IllegalStateException;".into(),
        ..Default::default()
    });
    let msg = vm.make_string(message.to_string());
    if let Value::Object(o) = &v {
        o.borrow_mut().fields.insert("detailMessage".into(), msg);
    }
    Fault::Exc(v)
}

fn illegal_argument(vm: &Vm, message: &str) -> Fault {
    native_exception(vm, "Ljava/lang/IllegalArgumentException;", message)
}

fn native_exception(vm: &Vm, class: &str, message: &str) -> Fault {
    let v = alloc_value(Object {
        class: class.into(),
        ..Default::default()
    });
    let msg = vm.make_string(message.to_string());
    if let Value::Object(o) = &v {
        o.borrow_mut().fields.insert("detailMessage".into(), msg);
    }
    Fault::Exc(v)
}

fn int_array_value(items: Vec<i32>) -> Value {
    alloc_value(Object {
        class: "[I".into(),
        array: Some(items.into_iter().map(Value::Int).collect()),
        ..Default::default()
    })
}

fn int_array_field(vm: &Vm, obj: &Value, name: &str) -> Vec<i32> {
    match vm.get_object_field(obj, name) {
        Some(Value::Object(o)) => o
            .borrow()
            .array
            .as_ref()
            .map(|a| {
                a.iter()
                    .map(|v| match v {
                        Value::Int(i) => *i,
                        _ => -1,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn pattern_compile(vm: &mut Vm, args: &[Value], flags: i32) -> VRes<Value> {
    let source = match args.first() {
        Some(v) if !native_nullish(v) => vm.value_text(v),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    let compiled = rx_compile(&source, flags)
        .map_err(|e| pattern_syntax_fault(vm, &source, &e))?;
    let obj = alloc_value(Object {
        class: "Ljava/util/regex/Pattern;".into(),
        ..Default::default()
    });
    let src_val = vm.make_string(source);
    vm.field_set(&obj, "pattern", src_val);
    vm.field_set(&obj, "flags", Value::Int(flags));
    vm.field_set(&obj, "groupCount", Value::Int(compiled.groups as i32));
    Ok(obj)
}

fn pattern_matcher(vm: &mut Vm, args: &[Value]) -> VRes<Value> {
    let pattern = match args.first() {
        Some(v) if !native_nullish(v) => v.clone(),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    let input = match args.get(1) {
        Some(v) if !native_nullish(v) => v.clone(),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    Ok(make_matcher(vm, pattern, input))
}

fn make_matcher(vm: &mut Vm, pattern: Value, input: Value) -> Value {
    let group_count = pattern_group_count(vm, &pattern);
    let matcher = alloc_value(Object {
        class: "Ljava/util/regex/Matcher;".into(),
        ..Default::default()
    });
    vm.field_set(&matcher, "pattern", pattern);
    vm.field_set(&matcher, "input", input);
    vm.field_set(&matcher, "groupCount", Value::Int(group_count));
    init_matcher_state(vm, &matcher, group_count);
    matcher
}

fn init_matcher_state(vm: &mut Vm, matcher: &Value, group_count: i32) {
    vm.field_set(matcher, "found", Value::Int(0));
    vm.field_set(matcher, "searchFrom", Value::Int(0));
    vm.field_set(matcher, "startPos", Value::Int(-1));
    vm.field_set(matcher, "endPos", Value::Int(-1));
    let len = (group_count.max(0) as usize) + 1;
    vm.field_set(matcher, "gstart", int_array_value(vec![-1; len]));
    vm.field_set(matcher, "gend", int_array_value(vec![-1; len]));
}

fn matcher_group_count(vm: &Vm, receiver: Option<&Value>) -> i32 {
    match receiver {
        Some(m) => match vm.get_object_field(m, "groupCount") {
            Some(Value::Int(i)) => i,
            _ => 0,
        },
        None => 0,
    }
}

fn matcher_pattern(vm: &Vm, matcher: &Value) -> (String, i32) {
    match vm.get_object_field(matcher, "pattern") {
        Some(p) => (pattern_source(vm, Some(&p)), pattern_flags(vm, &p)),
        None => (String::new(), 0),
    }
}

fn matcher_input_text(vm: &mut Vm, matcher: &Value) -> String {
    match vm.get_object_field(matcher, "input") {
        Some(v) => vm.object_to_string(&v),
        None => String::new(),
    }
}

fn matcher_store_match(vm: &mut Vm, matcher: &Value, rm: &RxMatch, next_search: usize) {
    vm.field_set(matcher, "found", Value::Int(1));
    vm.field_set(matcher, "startPos", Value::Int(rm.start as i32));
    vm.field_set(matcher, "endPos", Value::Int(rm.end as i32));
    vm.field_set(matcher, "searchFrom", Value::Int(next_search as i32));
    let len = rm.caps.len();
    let mut gs = vec![-1i32; len];
    let mut ge = vec![-1i32; len];
    for (i, cap) in rm.caps.iter().enumerate() {
        if let Some((s, e)) = cap {
            gs[i] = *s as i32;
            ge[i] = *e as i32;
        }
    }
    vm.field_set(matcher, "gstart", int_array_value(gs));
    vm.field_set(matcher, "gend", int_array_value(ge));
}

fn matcher_reset(vm: &mut Vm, matcher: &Value, input: Option<Value>) {
    if let Some(inp) = input {
        vm.field_set(matcher, "input", inp);
    }
    let gc = matcher_group_count(vm, Some(matcher));
    init_matcher_state(vm, matcher, gc);
}

fn matcher_matches(vm: &mut Vm, args: &[Value]) -> VRes<Value> {
    let matcher = match args.first() {
        Some(v) if !native_nullish(v) => v.clone(),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    let (source, flags) = matcher_pattern(vm, &matcher);
    let compiled = rx_compile(&source, flags)
        .map_err(|e| pattern_syntax_fault(vm, &source, &e))?;
    let text = matcher_input_text(vm, &matcher);
    let chars: Vec<char> = text.chars().collect();
    match rx_match_full(&compiled, &chars) {
        Some(rm) => {
            let end = rm.end;
            matcher_store_match(vm, &matcher, &rm, end);
            Ok(Value::Int(1))
        }
        None => {
            vm.field_set(&matcher, "found", Value::Int(0));
            vm.field_set(&matcher, "searchFrom", Value::Int(0));
            Ok(Value::Int(0))
        }
    }
}

fn matcher_find(vm: &mut Vm, args: &[Value], explicit_from: Option<i32>) -> VRes<Value> {
    let matcher = match args.first() {
        Some(v) if !native_nullish(v) => v.clone(),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    let (source, flags) = matcher_pattern(vm, &matcher);
    let compiled = rx_compile(&source, flags)
        .map_err(|e| pattern_syntax_fault(vm, &source, &e))?;
    let text = matcher_input_text(vm, &matcher);
    let chars: Vec<char> = text.chars().collect();
    let from = match explicit_from {
        Some(f) => f,
        None => match vm.get_object_field(&matcher, "searchFrom") {
            Some(Value::Int(i)) => i,
            _ => 0,
        },
    };
    if from < 0 || from as usize > chars.len() {
        vm.field_set(&matcher, "found", Value::Int(0));
        return Ok(Value::Int(0));
    }
    match rx_search(&compiled, &chars, from as usize) {
        Some(rm) => {
            let next = if rm.end == rm.start {
                rm.end + 1
            } else {
                rm.end
            };
            matcher_store_match(vm, &matcher, &rm, next);
            Ok(Value::Int(1))
        }
        None => {
            vm.field_set(&matcher, "found", Value::Int(0));
            vm.field_set(&matcher, "searchFrom", Value::Int(chars.len() as i32 + 1));
            Ok(Value::Int(0))
        }
    }
}

fn matcher_group(vm: &mut Vm, args: &[Value], group: i32) -> VRes<Value> {
    let matcher = match args.first() {
        Some(v) if !native_nullish(v) => v.clone(),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    let found = matches!(vm.get_object_field(&matcher, "found"), Some(Value::Int(i)) if i != 0);
    if !found {
        return Err(illegal_state(vm, "No match found"));
    }
    let gs = int_array_field(vm, &matcher, "gstart");
    let ge = int_array_field(vm, &matcher, "gend");
    if group < 0 || group as usize >= gs.len() {
        return Err(vm.make_exception("Ljava/lang/IndexOutOfBoundsException;"));
    }
    let s = gs[group as usize];
    let e = ge[group as usize];
    if s < 0 || e < 0 {
        return Ok(Value::Null);
    }
    let text = matcher_input_text(vm, &matcher);
    let chars: Vec<char> = text.chars().collect();
    let out: String = chars[s as usize..e as usize].iter().collect();
    Ok(vm.make_string(out))
}

fn matcher_span(vm: &mut Vm, args: &[Value], is_start: bool, group: Option<i32>) -> VRes<Value> {
    let matcher = match args.first() {
        Some(v) if !native_nullish(v) => v.clone(),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    let found = matches!(vm.get_object_field(&matcher, "found"), Some(Value::Int(i)) if i != 0);
    if !found {
        return Err(illegal_state(vm, "No match found"));
    }
    let gs = int_array_field(vm, &matcher, "gstart");
    let ge = int_array_field(vm, &matcher, "gend");
    let idx = match group {
        Some(g) => {
            if g < 0 || g as usize >= gs.len() {
                return Err(vm.make_exception("Ljava/lang/IndexOutOfBoundsException;"));
            }
            g as usize
        }
        None => 0,
    };
    let (s, e) = (gs[idx], ge[idx]);
    if s < 0 || e < 0 {
        return Ok(Value::Int(-1));
    }
    let text = matcher_input_text(vm, &matcher);
    let chars: Vec<char> = text.chars().collect();
    let pos = if is_start { s } else { e } as usize;
    let offset: usize = chars[..pos.min(chars.len())].iter().map(|c| c.len_utf16()).sum();
    Ok(Value::Int(offset as i32))
}

fn pattern_split(vm: &mut Vm, args: &[Value], limit: i32) -> VRes<Value> {
    let pattern = match args.first() {
        Some(v) if !native_nullish(v) => v.clone(),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    let text = match args.get(1) {
        Some(v) if !native_nullish(v) => vm.object_to_string(v),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    let source = pattern_source(vm, Some(&pattern));
    let flags = pattern_flags(vm, &pattern);
    let compiled = rx_compile(&source, flags)
        .map_err(|e| pattern_syntax_fault(vm, &source, &e))?;
    let input: Vec<char> = text.chars().collect();
    let parts = regex_split(&input, &compiled, limit);
    let items: Vec<Value> = parts.into_iter().map(|p| vm.make_string(p)).collect();
    Ok(alloc_value(Object {
        class: "[Ljava/lang/String;".into(),
        array: Some(items),
        ..Default::default()
    }))
}

fn expand_replacement(
    input: &[char],
    rm: &RxMatch,
    replacement: &str,
) -> Result<String, String> {
    let repl: Vec<char> = replacement.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < repl.len() {
        let c = repl[i];
        if c == '\\' {
            i += 1;
            if i >= repl.len() {
                return Err("character to be escaped is missing".into());
            }
            out.push(repl[i]);
            i += 1;
        } else if c == '$' {
            i += 1;
            if i >= repl.len() || !repl[i].is_ascii_digit() {
                return Err("Illegal group reference".into());
            }
            let mut n = 0usize;
            while i < repl.len() && repl[i].is_ascii_digit() {
                n = n * 10 + (repl[i] as u8 - b'0') as usize;
                i += 1;
            }
            if n >= rm.caps.len() {
                return Err(format!("No group {n}"));
            }
            if let Some((s, e)) = rm.caps[n] {
                out.extend(&input[s..e]);
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    Ok(out)
}

fn string_replace_regex(vm: &mut Vm, args: &[Value], all: bool) -> VRes<Value> {
    let text = arg_text(vm, args, 0);
    let pattern = match args.get(1) {
        Some(v) if !native_nullish(v) => vm.value_text(v),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    let replacement = match args.get(2) {
        Some(v) if !native_nullish(v) => vm.value_text(v),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    let compiled = rx_compile(&pattern, 0)
        .map_err(|e| pattern_syntax_fault(vm, &pattern, &e))?;
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut last = 0usize;
    let mut search = 0usize;
    loop {
        if search > chars.len() {
            break;
        }
        let Some(rm) = rx_search(&compiled, &chars, search) else {
            break;
        };
        out.extend(&chars[last..rm.start]);
        match expand_replacement(&chars, &rm, &replacement) {
            Ok(rep) => out.push_str(&rep),
            Err(e) if e.starts_with("No group") => {
                return Err(native_exception(vm, "Ljava/lang/IndexOutOfBoundsException;", &e));
            }
            Err(e) => return Err(illegal_argument(vm, &e)),
        }
        last = rm.end;
        if !all {
            break;
        }
        search = if rm.end == rm.start {
            rm.end + 1
        } else {
            rm.end
        };
    }
    out.extend(&chars[last..]);
    Ok(vm.make_string(out))
}

fn string_split(vm: &mut Vm, args: &[Value], limit: i32) -> VRes<Value> {
    let text = arg_text(vm, args, 0);
    let pattern = match args.get(1) {
        Some(v) if !native_nullish(v) => vm.value_text(v),
        _ => return Err(vm.make_exception("Ljava/lang/NullPointerException;")),
    };
    let compiled = rx_compile(&pattern, 0)
        .map_err(|e| pattern_syntax_fault(vm, &pattern, &e))?;
    let input: Vec<char> = text.chars().collect();
    let parts = regex_split(&input, &compiled, limit);
    let items: Vec<Value> = parts.into_iter().map(|p| vm.make_string(p)).collect();
    Ok(alloc_value(Object {
        class: "[Ljava/lang/String;".into(),
        array: Some(items),
        ..Default::default()
    }))
}
