// SPDX-License-Identifier: GPL-3.0-or-later
//! Real Vulkan 1.1+ host ICD bridge loaded dynamically via `libloading`.
//! Queries host `vulkan-1.dll` / `libvulkan.so.1` for instance version,
//! physical devices, and `VkPhysicalDeviceProperties` (raw 824-byte C ABI).

use anyhow::{bail, Context, Result};
use libloading::Library;
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CString};
use std::ptr;

pub const VK_SUCCESS: i32 = 0;
pub const VK_API_VERSION_1_0: u32 = 1 << 22;
pub const VK_STRUCTURE_TYPE_APPLICATION_INFO: u32 = 0;
pub const VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO: u32 = 1;
pub const VK_PHYSICAL_DEVICE_PROPERTIES_SIZE: usize = 824;

#[repr(C)]
struct VkApplicationInfo {
    s_type: u32,
    p_next: *const c_void,
    p_application_name: *const c_char,
    application_version: u32,
    p_engine_name: *const c_char,
    engine_version: u32,
    api_version: u32,
}

#[repr(C)]
struct VkInstanceCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    p_application_info: *const VkApplicationInfo,
    enabled_layer_count: u32,
    pp_enabled_layer_names: *const *const c_char,
    enabled_extension_count: u32,
    pp_enabled_extension_names: *const *const c_char,
}

type VkEnumerateInstanceVersionFn = unsafe extern "C" fn(*mut u32) -> i32;
type VkCreateInstanceFn =
    unsafe extern "C" fn(*const VkInstanceCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyInstanceFn = unsafe extern "C" fn(*mut c_void, *const c_void);
type VkEnumeratePhysicalDevicesFn =
    unsafe extern "C" fn(*mut c_void, *mut u32, *mut *mut c_void) -> i32;
type VkGetPhysicalDevicePropertiesFn = unsafe extern "C" fn(*mut c_void, *mut u8);

unsafe fn load_sym<T: Copy>(lib: &Library, name: &[u8]) -> Result<T> {
    let sym = lib
        .get::<T>(name)
        .with_context(|| format!("missing Vulkan symbol {}", String::from_utf8_lossy(name)))?;
    Ok(*sym)
}

pub struct VulkanHostBridge {
    vk_enum_version: Option<VkEnumerateInstanceVersionFn>,
    vk_create_instance: VkCreateInstanceFn,
    vk_destroy_instance: VkDestroyInstanceFn,
    vk_enum_phys_devs: VkEnumeratePhysicalDevicesFn,
    vk_get_phys_props: VkGetPhysicalDevicePropertiesFn,

    instances: HashMap<u64, *mut c_void>,
    phys_devs: HashMap<u64, *mut c_void>,
    next_handle: u64,

    // Keep library alive until after Drop destroys all VkInstance handles.
    _lib: Library,
}

impl VulkanHostBridge {
    pub fn load() -> Result<Self> {
        #[cfg(windows)]
        let candidates = ["vulkan-1.dll"];
        #[cfg(not(windows))]
        let candidates = ["libvulkan.so.1", "libvulkan.so"];

        let lib = candidates
            .iter()
            .find_map(|n| unsafe { Library::new(n) }.ok())
            .context("host Vulkan loader unavailable")?;

        unsafe {
            let vk_enum_version: Option<VkEnumerateInstanceVersionFn> =
                load_sym(&lib, b"vkEnumerateInstanceVersion\0").ok();
            let vk_create_instance: VkCreateInstanceFn = load_sym(&lib, b"vkCreateInstance\0")?;
            let vk_destroy_instance: VkDestroyInstanceFn = load_sym(&lib, b"vkDestroyInstance\0")?;
            let vk_enum_phys_devs: VkEnumeratePhysicalDevicesFn =
                load_sym(&lib, b"vkEnumeratePhysicalDevices\0")?;
            let vk_get_phys_props: VkGetPhysicalDevicePropertiesFn =
                load_sym(&lib, b"vkGetPhysicalDeviceProperties\0")?;

            Ok(Self {
                vk_enum_version,
                vk_create_instance,
                vk_destroy_instance,
                vk_enum_phys_devs,
                vk_get_phys_props,
                instances: HashMap::new(),
                phys_devs: HashMap::new(),
                next_handle: 0x2000,
                _lib: lib,
            })
        }
    }

    pub fn enumerate_instance_version(&self) -> u32 {
        let Some(f) = self.vk_enum_version else {
            return VK_API_VERSION_1_0;
        };
        let mut ver: u32 = VK_API_VERSION_1_0;
        let rc = unsafe { f(&mut ver) };
        if rc == VK_SUCCESS {
            ver
        } else {
            VK_API_VERSION_1_0
        }
    }

    pub fn create_instance(&mut self, app_name: &str, api_version: u32) -> Result<u64> {
        let c_app = CString::new(app_name).unwrap_or_else(|_| CString::new("minidex-m8").unwrap());
        let c_eng = CString::new("minidex-m8").unwrap();
        let app_info = VkApplicationInfo {
            s_type: VK_STRUCTURE_TYPE_APPLICATION_INFO,
            p_next: ptr::null(),
            p_application_name: c_app.as_ptr(),
            application_version: 1,
            p_engine_name: c_eng.as_ptr(),
            engine_version: 1,
            api_version: if api_version == 0 {
                VK_API_VERSION_1_0
            } else {
                api_version
            },
        };
        let ci = VkInstanceCreateInfo {
            s_type: VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            p_application_info: &app_info,
            enabled_layer_count: 0,
            pp_enabled_layer_names: ptr::null(),
            enabled_extension_count: 0,
            pp_enabled_extension_names: ptr::null(),
        };
        let mut raw_inst: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_instance)(&ci, ptr::null(), &mut raw_inst) };
        if rc != VK_SUCCESS || raw_inst.is_null() {
            bail!("vkCreateInstance failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.instances.insert(h, raw_inst);
        Ok(h)
    }

    pub fn destroy_instance(&mut self, handle: u64) {
        if let Some(raw) = self.instances.remove(&handle) {
            unsafe { (self.vk_destroy_instance)(raw, ptr::null()) };
        }
    }

    pub fn enumerate_physical_devices(&mut self, inst_handle: u64) -> Result<Vec<u64>> {
        let Some(&raw_inst) = self.instances.get(&inst_handle) else {
            bail!("unknown VkInstance handle {inst_handle:#x}");
        };
        let mut count: u32 = 0;
        let rc = unsafe { (self.vk_enum_phys_devs)(raw_inst, &mut count, ptr::null_mut()) };
        if rc != VK_SUCCESS {
            bail!("vkEnumeratePhysicalDevices(count) failed (VkResult={rc})");
        }
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut raws = vec![ptr::null_mut(); count as usize];
        let rc = unsafe { (self.vk_enum_phys_devs)(raw_inst, &mut count, raws.as_mut_ptr()) };
        if rc != VK_SUCCESS {
            bail!("vkEnumeratePhysicalDevices failed (VkResult={rc})");
        }
        let mut handles = Vec::with_capacity(count as usize);
        for raw in raws.into_iter().take(count as usize) {
            let h = self.next_handle;
            self.next_handle += 1;
            self.phys_devs.insert(h, raw);
            handles.push(h);
        }
        Ok(handles)
    }

    pub fn get_physical_device_properties_bytes(&self, phys_handle: u64) -> Result<Vec<u8>> {
        let Some(&raw_phys) = self.phys_devs.get(&phys_handle) else {
            bail!("unknown VkPhysicalDevice handle {phys_handle:#x}");
        };
        let mut buf = vec![0u8; VK_PHYSICAL_DEVICE_PROPERTIES_SIZE];
        unsafe { (self.vk_get_phys_props)(raw_phys, buf.as_mut_ptr()) };
        Ok(buf)
    }
}

impl Drop for VulkanHostBridge {
    fn drop(&mut self) {
        let raws: Vec<*mut c_void> = self.instances.drain().map(|(_, v)| v).collect();
        for raw in raws {
            unsafe { (self.vk_destroy_instance)(raw, ptr::null()) };
        }
    }
}
