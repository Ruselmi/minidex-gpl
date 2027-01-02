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
pub const VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO: u32 = 2;
pub const VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO: u32 = 3;
pub const VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO: u32 = 16;
pub const VK_PHYSICAL_DEVICE_PROPERTIES_SIZE: usize = 824;
pub const VK_QUEUE_FAMILY_PROPERTIES_SIZE: usize = 24;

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

#[repr(C)]
struct VkDeviceQueueCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    queue_family_index: u32,
    queue_count: u32,
    p_queue_priorities: *const f32,
}

#[repr(C)]
struct VkDeviceCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    queue_create_info_count: u32,
    p_queue_create_infos: *const VkDeviceQueueCreateInfo,
    enabled_layer_count: u32,
    pp_enabled_layer_names: *const *const c_char,
    enabled_extension_count: u32,
    pp_enabled_extension_names: *const *const c_char,
    p_enabled_features: *const c_void,
}

#[repr(C)]
struct VkShaderModuleCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    code_size: usize,
    p_code: *const u32,
}

type VkEnumerateInstanceVersionFn = unsafe extern "C" fn(*mut u32) -> i32;
type VkCreateInstanceFn =
    unsafe extern "C" fn(*const VkInstanceCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyInstanceFn = unsafe extern "C" fn(*mut c_void, *const c_void);
type VkEnumeratePhysicalDevicesFn =
    unsafe extern "C" fn(*mut c_void, *mut u32, *mut *mut c_void) -> i32;
type VkGetPhysicalDevicePropertiesFn = unsafe extern "C" fn(*mut c_void, *mut u8);
type VkGetPhysicalDeviceQueueFamilyPropertiesFn =
    unsafe extern "C" fn(*mut c_void, *mut u32, *mut u8);
type VkCreateDeviceFn =
    unsafe extern "C" fn(*mut c_void, *const VkDeviceCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyDeviceFn = unsafe extern "C" fn(*mut c_void, *const c_void);
type VkGetDeviceQueueFn = unsafe extern "C" fn(*mut c_void, u32, u32, *mut *mut c_void);
type VkCreateShaderModuleFn = unsafe extern "C" fn(
    *mut c_void,
    *const VkShaderModuleCreateInfo,
    *const c_void,
    *mut *mut c_void,
) -> i32;
type VkDestroyShaderModuleFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);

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
    vk_get_queue_family_props: VkGetPhysicalDeviceQueueFamilyPropertiesFn,
    vk_create_device: VkCreateDeviceFn,
    vk_destroy_device: VkDestroyDeviceFn,
    vk_get_device_queue: VkGetDeviceQueueFn,
    vk_create_shader_module: VkCreateShaderModuleFn,
    vk_destroy_shader_module: VkDestroyShaderModuleFn,

    instances: HashMap<u64, *mut c_void>,
    phys_devs: HashMap<u64, *mut c_void>,
    devices: HashMap<u64, *mut c_void>,
    queues: HashMap<u64, *mut c_void>,
    shader_modules: HashMap<u64, (u64, *mut c_void)>,
    next_handle: u64,

    // Keep library alive until after Drop destroys all Vulkan handles.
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
            let vk_get_queue_family_props: VkGetPhysicalDeviceQueueFamilyPropertiesFn =
                load_sym(&lib, b"vkGetPhysicalDeviceQueueFamilyProperties\0")?;
            let vk_create_device: VkCreateDeviceFn = load_sym(&lib, b"vkCreateDevice\0")?;
            let vk_destroy_device: VkDestroyDeviceFn = load_sym(&lib, b"vkDestroyDevice\0")?;
            let vk_get_device_queue: VkGetDeviceQueueFn = load_sym(&lib, b"vkGetDeviceQueue\0")?;
            let vk_create_shader_module: VkCreateShaderModuleFn =
                load_sym(&lib, b"vkCreateShaderModule\0")?;
            let vk_destroy_shader_module: VkDestroyShaderModuleFn =
                load_sym(&lib, b"vkDestroyShaderModule\0")?;

            Ok(Self {
                vk_enum_version,
                vk_create_instance,
                vk_destroy_instance,
                vk_enum_phys_devs,
                vk_get_phys_props,
                vk_get_queue_family_props,
                vk_create_device,
                vk_destroy_device,
                vk_get_device_queue,
                vk_create_shader_module,
                vk_destroy_shader_module,
                instances: HashMap::new(),
                phys_devs: HashMap::new(),
                devices: HashMap::new(),
                queues: HashMap::new(),
                shader_modules: HashMap::new(),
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

    pub fn get_queue_family_properties_bytes(&self, phys_handle: u64) -> Result<(u32, Vec<u8>)> {
        let Some(&raw_phys) = self.phys_devs.get(&phys_handle) else {
            bail!("unknown VkPhysicalDevice handle {phys_handle:#x}");
        };
        let mut count: u32 = 0;
        unsafe { (self.vk_get_queue_family_props)(raw_phys, &mut count, ptr::null_mut()) };
        if count == 0 {
            return Ok((0, Vec::new()));
        }
        let mut buf = vec![0u8; (count as usize) * VK_QUEUE_FAMILY_PROPERTIES_SIZE];
        unsafe { (self.vk_get_queue_family_props)(raw_phys, &mut count, buf.as_mut_ptr()) };
        buf.truncate((count as usize) * VK_QUEUE_FAMILY_PROPERTIES_SIZE);
        Ok((count, buf))
    }

    pub fn create_device(&mut self, phys_handle: u64, queue_family_index: u32) -> Result<u64> {
        let Some(&raw_phys) = self.phys_devs.get(&phys_handle) else {
            bail!("unknown VkPhysicalDevice handle {phys_handle:#x}");
        };
        let priority: f32 = 1.0;
        let qci = VkDeviceQueueCreateInfo {
            s_type: VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            queue_family_index,
            queue_count: 1,
            p_queue_priorities: &priority,
        };
        let dci = VkDeviceCreateInfo {
            s_type: VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            queue_create_info_count: 1,
            p_queue_create_infos: &qci,
            enabled_layer_count: 0,
            pp_enabled_layer_names: ptr::null(),
            enabled_extension_count: 0,
            pp_enabled_extension_names: ptr::null(),
            p_enabled_features: ptr::null(),
        };
        let mut raw_dev: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_device)(raw_phys, &dci, ptr::null(), &mut raw_dev) };
        if rc != VK_SUCCESS || raw_dev.is_null() {
            bail!("vkCreateDevice failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.devices.insert(h, raw_dev);
        Ok(h)
    }

    pub fn destroy_device(&mut self, dev_handle: u64) {
        let Some(raw_dev) = self.devices.remove(&dev_handle) else {
            return;
        };
        let stale_mods: Vec<u64> = self
            .shader_modules
            .iter()
            .filter_map(|(&mh, &(dh, _))| if dh == dev_handle { Some(mh) } else { None })
            .collect();
        for mh in stale_mods {
            if let Some((_, raw_mod)) = self.shader_modules.remove(&mh) {
                unsafe { (self.vk_destroy_shader_module)(raw_dev, raw_mod, ptr::null()) };
            }
        }
        unsafe { (self.vk_destroy_device)(raw_dev, ptr::null()) };
    }

    pub fn get_device_queue(
        &mut self,
        dev_handle: u64,
        family: u32,
        queue_index: u32,
    ) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let mut raw_queue: *mut c_void = ptr::null_mut();
        unsafe { (self.vk_get_device_queue)(raw_dev, family, queue_index, &mut raw_queue) };
        if raw_queue.is_null() {
            bail!("vkGetDeviceQueue returned null queue");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.queues.insert(h, raw_queue);
        Ok(h)
    }

    pub fn create_shader_module(&mut self, dev_handle: u64, spirv: &[u32]) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        if spirv.is_empty() {
            bail!("SPIR-V shader module code is empty");
        }
        let smci = VkShaderModuleCreateInfo {
            s_type: VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            code_size: spirv.len() * std::mem::size_of::<u32>(),
            p_code: spirv.as_ptr(),
        };
        let mut raw_mod: *mut c_void = ptr::null_mut();
        let rc =
            unsafe { (self.vk_create_shader_module)(raw_dev, &smci, ptr::null(), &mut raw_mod) };
        if rc != VK_SUCCESS || raw_mod.is_null() {
            bail!("vkCreateShaderModule failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.shader_modules.insert(h, (dev_handle, raw_mod));
        Ok(h)
    }

    pub fn destroy_shader_module(&mut self, dev_handle: u64, mod_handle: u64) {
        let Some(&(owner_dev, _)) = self.shader_modules.get(&mod_handle) else {
            return;
        };
        if owner_dev != dev_handle {
            return;
        }
        if let (Some((_, raw_mod)), Some(&raw_dev)) =
            (self.shader_modules.remove(&mod_handle), self.devices.get(&dev_handle))
        {
            unsafe { (self.vk_destroy_shader_module)(raw_dev, raw_mod, ptr::null()) };
        }
    }
}

impl Drop for VulkanHostBridge {
    fn drop(&mut self) {
        let mods: Vec<(u64, *mut c_void)> = self.shader_modules.drain().map(|(_, v)| v).collect();
        for (dev_handle, raw_mod) in mods {
            if let Some(&raw_dev) = self.devices.get(&dev_handle) {
                unsafe { (self.vk_destroy_shader_module)(raw_dev, raw_mod, ptr::null()) };
            }
        }
        self.queues.clear();
        let devs: Vec<*mut c_void> = self.devices.drain().map(|(_, v)| v).collect();
        for raw_dev in devs {
            unsafe { (self.vk_destroy_device)(raw_dev, ptr::null()) };
        }
        let raws: Vec<*mut c_void> = self.instances.drain().map(|(_, v)| v).collect();
        for raw in raws {
            unsafe { (self.vk_destroy_instance)(raw, ptr::null()) };
        }
    }
}
