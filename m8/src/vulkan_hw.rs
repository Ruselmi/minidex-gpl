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
pub const VK_STRUCTURE_TYPE_SUBMIT_INFO: u32 = 4;
pub const VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO: u32 = 5;
pub const VK_STRUCTURE_TYPE_FENCE_CREATE_INFO: u32 = 8;
pub const VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO: u32 = 12;
pub const VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO: u32 = 39;
pub const VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO: u32 = 40;
pub const VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO: u32 = 42;
pub const VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO: u32 = 14;
pub const VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO: u32 = 15;
pub const VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO: u32 = 30;
pub const VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO: u32 = 31;
pub const VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO: u32 = 32;
pub const VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO: u32 = 38;
pub const VK_IMAGE_TYPE_2D: u32 = 1;
pub const VK_SAMPLE_COUNT_1_BIT: u32 = 1;
pub const VK_IMAGE_TILING_OPTIMAL: u32 = 0;
pub const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;
pub const VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL: u32 = 2;
pub const VK_ATTACHMENT_LOAD_OP_CLEAR: u32 = 1;
pub const VK_ATTACHMENT_LOAD_OP_DONT_CARE: u32 = 2;
pub const VK_ATTACHMENT_STORE_OP_STORE: u32 = 0;
pub const VK_ATTACHMENT_STORE_OP_DONT_CARE: u32 = 1;
pub const VK_PIPELINE_BIND_POINT_GRAPHICS: u32 = 0;
pub const VK_COMMAND_BUFFER_LEVEL_PRIMARY: u32 = 0;
pub const VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT: u32 = 0x2;
pub const VK_FENCE_CREATE_SIGNALED_BIT: u32 = 0x1;
pub const VK_SHARING_MODE_EXCLUSIVE: u32 = 0;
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

#[repr(C)]
struct VkCommandPoolCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    queue_family_index: u32,
}

#[repr(C)]
struct VkCommandBufferAllocateInfo {
    s_type: u32,
    p_next: *const c_void,
    command_pool: *mut c_void,
    level: u32,
    command_buffer_count: u32,
}

#[repr(C)]
struct VkCommandBufferBeginInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    p_inheritance_info: *const c_void,
}

#[repr(C)]
struct VkSubmitInfo {
    s_type: u32,
    p_next: *const c_void,
    wait_semaphore_count: u32,
    p_wait_semaphores: *const *mut c_void,
    p_wait_dst_stage_mask: *const u32,
    command_buffer_count: u32,
    p_command_buffers: *const *mut c_void,
    signal_semaphore_count: u32,
    p_signal_semaphores: *const *mut c_void,
}

#[repr(C)]
struct VkFenceCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
}

#[repr(C)]
struct VkBufferCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    size: u64,
    usage: u32,
    sharing_mode: u32,
    queue_family_index_count: u32,
    p_queue_family_indices: *const u32,
}

#[repr(C)]
#[derive(Default)]
struct VkMemoryRequirements {
    size: u64,
    alignment: u64,
    memory_type_bits: u32,
}

#[repr(C)]
struct VkMemoryAllocateInfo {
    s_type: u32,
    p_next: *const c_void,
    allocation_size: u64,
    memory_type_index: u32,
}

#[repr(C)]
struct VkExtent3D {
    width: u32,
    height: u32,
    depth: u32,
}

#[repr(C)]
struct VkImageCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    image_type: u32,
    format: u32,
    extent: VkExtent3D,
    mip_levels: u32,
    array_layers: u32,
    samples: u32,
    tiling: u32,
    usage: u32,
    sharing_mode: u32,
    queue_family_index_count: u32,
    p_queue_family_indices: *const u32,
    initial_layout: u32,
}

#[repr(C)]
struct VkSamplerCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    mag_filter: u32,
    min_filter: u32,
    mipmap_mode: u32,
    address_mode_u: u32,
    address_mode_v: u32,
    address_mode_w: u32,
    mip_lod_bias: f32,
    anisotropy_enable: u32,
    max_anisotropy: f32,
    compare_enable: u32,
    compare_op: u32,
    min_lod: f32,
    max_lod: f32,
    border_color: u32,
    unnormalized_coordinates: u32,
}

#[repr(C)]
struct VkAttachmentDescription {
    flags: u32,
    format: u32,
    samples: u32,
    load_op: u32,
    store_op: u32,
    stencil_load_op: u32,
    stencil_store_op: u32,
    initial_layout: u32,
    final_layout: u32,
}

#[repr(C)]
struct VkAttachmentReference {
    attachment: u32,
    layout: u32,
}

#[repr(C)]
struct VkSubpassDescription {
    flags: u32,
    pipeline_bind_point: u32,
    input_attachment_count: u32,
    p_input_attachments: *const VkAttachmentReference,
    color_attachment_count: u32,
    p_color_attachments: *const VkAttachmentReference,
    p_resolve_attachments: *const VkAttachmentReference,
    p_depth_stencil_attachment: *const VkAttachmentReference,
    preserve_attachment_count: u32,
    p_preserve_attachments: *const u32,
}

#[repr(C)]
struct VkRenderPassCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    attachment_count: u32,
    p_attachments: *const VkAttachmentDescription,
    subpass_count: u32,
    p_subpasses: *const VkSubpassDescription,
    dependency_count: u32,
    p_dependencies: *const c_void,
}

#[repr(C)]
struct VkDescriptorSetLayoutCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    binding_count: u32,
    p_bindings: *const c_void,
}

#[repr(C)]
struct VkPipelineLayoutCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    set_layout_count: u32,
    p_set_layouts: *const *mut c_void,
    push_constant_range_count: u32,
    p_push_constant_ranges: *const c_void,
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
type VkCreateCommandPoolFn = unsafe extern "C" fn(
    *mut c_void,
    *const VkCommandPoolCreateInfo,
    *const c_void,
    *mut *mut c_void,
) -> i32;
type VkDestroyCommandPoolFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkAllocateCommandBuffersFn = unsafe extern "C" fn(
    *mut c_void,
    *const VkCommandBufferAllocateInfo,
    *mut *mut c_void,
) -> i32;
type VkBeginCommandBufferFn =
    unsafe extern "C" fn(*mut c_void, *const VkCommandBufferBeginInfo) -> i32;
type VkEndCommandBufferFn = unsafe extern "C" fn(*mut c_void) -> i32;
type VkQueueSubmitFn =
    unsafe extern "C" fn(*mut c_void, u32, *const VkSubmitInfo, *mut c_void) -> i32;
type VkQueueWaitIdleFn = unsafe extern "C" fn(*mut c_void) -> i32;
type VkCreateFenceFn =
    unsafe extern "C" fn(*mut c_void, *const VkFenceCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyFenceFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkWaitForFencesFn =
    unsafe extern "C" fn(*mut c_void, u32, *const *mut c_void, u32, u64) -> i32;
type VkCreateBufferFn =
    unsafe extern "C" fn(*mut c_void, *const VkBufferCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyBufferFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkGetBufferMemoryRequirementsFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut VkMemoryRequirements);
type VkAllocateMemoryFn = unsafe extern "C" fn(
    *mut c_void,
    *const VkMemoryAllocateInfo,
    *const c_void,
    *mut *mut c_void,
) -> i32;
type VkFreeMemoryFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkBindBufferMemoryFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, u64) -> i32;
type VkMapMemoryFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u64, u64, u32, *mut *mut c_void) -> i32;
type VkUnmapMemoryFn = unsafe extern "C" fn(*mut c_void, *mut c_void);
type VkCreateImageFn =
    unsafe extern "C" fn(*mut c_void, *const VkImageCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyImageFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkGetImageMemoryRequirementsFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut VkMemoryRequirements);
type VkBindImageMemoryFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, u64) -> i32;
type VkCreateImageViewFn =
    unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyImageViewFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkCreateSamplerFn = unsafe extern "C" fn(
    *mut c_void,
    *const VkSamplerCreateInfo,
    *const c_void,
    *mut *mut c_void,
) -> i32;
type VkDestroySamplerFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkCreateRenderPassFn = unsafe extern "C" fn(
    *mut c_void,
    *const VkRenderPassCreateInfo,
    *const c_void,
    *mut *mut c_void,
) -> i32;
type VkDestroyRenderPassFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkCreatePipelineLayoutFn = unsafe extern "C" fn(
    *mut c_void,
    *const VkPipelineLayoutCreateInfo,
    *const c_void,
    *mut *mut c_void,
) -> i32;
type VkDestroyPipelineLayoutFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkCreateDescriptorSetLayoutFn = unsafe extern "C" fn(
    *mut c_void,
    *const VkDescriptorSetLayoutCreateInfo,
    *const c_void,
    *mut *mut c_void,
) -> i32;
type VkDestroyDescriptorSetLayoutFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkCmdBindPipelineFn = unsafe extern "C" fn(*mut c_void, u32, *mut c_void);
type VkCmdDrawFn = unsafe extern "C" fn(*mut c_void, u32, u32, u32, u32);
type VkCmdDrawIndexedFn = unsafe extern "C" fn(*mut c_void, u32, u32, u32, i32, u32);
type VkCmdDispatchFn = unsafe extern "C" fn(*mut c_void, u32, u32, u32);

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
    vk_create_command_pool: VkCreateCommandPoolFn,
    vk_destroy_command_pool: VkDestroyCommandPoolFn,
    vk_allocate_command_buffers: VkAllocateCommandBuffersFn,
    vk_begin_command_buffer: VkBeginCommandBufferFn,
    vk_end_command_buffer: VkEndCommandBufferFn,
    vk_queue_submit: VkQueueSubmitFn,
    vk_queue_wait_idle: VkQueueWaitIdleFn,
    vk_create_fence: VkCreateFenceFn,
    vk_destroy_fence: VkDestroyFenceFn,
    vk_wait_for_fences: VkWaitForFencesFn,
    vk_create_buffer: VkCreateBufferFn,
    vk_destroy_buffer: VkDestroyBufferFn,
    vk_get_buffer_memory_requirements: VkGetBufferMemoryRequirementsFn,
    vk_allocate_memory: VkAllocateMemoryFn,
    vk_free_memory: VkFreeMemoryFn,
    vk_bind_buffer_memory: VkBindBufferMemoryFn,
    vk_map_memory: VkMapMemoryFn,
    vk_unmap_memory: VkUnmapMemoryFn,
    vk_create_image: VkCreateImageFn,
    vk_destroy_image: VkDestroyImageFn,
    #[allow(dead_code)]
    vk_get_image_memory_requirements: VkGetImageMemoryRequirementsFn,
    #[allow(dead_code)]
    vk_bind_image_memory: VkBindImageMemoryFn,
    #[allow(dead_code)]
    vk_create_image_view: VkCreateImageViewFn,
    vk_destroy_image_view: VkDestroyImageViewFn,
    vk_create_sampler: VkCreateSamplerFn,
    vk_destroy_sampler: VkDestroySamplerFn,
    vk_create_render_pass: VkCreateRenderPassFn,
    vk_destroy_render_pass: VkDestroyRenderPassFn,
    vk_create_pipeline_layout: VkCreatePipelineLayoutFn,
    vk_destroy_pipeline_layout: VkDestroyPipelineLayoutFn,
    vk_create_descriptor_set_layout: VkCreateDescriptorSetLayoutFn,
    vk_destroy_descriptor_set_layout: VkDestroyDescriptorSetLayoutFn,
    #[allow(dead_code)]
    vk_cmd_bind_pipeline: VkCmdBindPipelineFn,
    vk_cmd_draw: VkCmdDrawFn,
    vk_cmd_draw_indexed: VkCmdDrawIndexedFn,
    vk_cmd_dispatch: VkCmdDispatchFn,

    instances: HashMap<u64, *mut c_void>,
    phys_devs: HashMap<u64, *mut c_void>,
    devices: HashMap<u64, *mut c_void>,
    queues: HashMap<u64, *mut c_void>,
    shader_modules: HashMap<u64, (u64, *mut c_void)>,
    cmd_pools: HashMap<u64, (u64, *mut c_void)>,
    cmd_buffers: HashMap<u64, (u64, u64, *mut c_void)>,
    fences: HashMap<u64, (u64, *mut c_void)>,
    buffers: HashMap<u64, (u64, *mut c_void)>,
    memories: HashMap<u64, (u64, *mut c_void)>,
    images: HashMap<u64, (u64, *mut c_void)>,
    image_views: HashMap<u64, (u64, *mut c_void)>,
    samplers: HashMap<u64, (u64, *mut c_void)>,
    render_passes: HashMap<u64, (u64, *mut c_void)>,
    pipeline_layouts: HashMap<u64, (u64, *mut c_void)>,
    descriptor_set_layouts: HashMap<u64, (u64, *mut c_void)>,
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
            let vk_create_command_pool: VkCreateCommandPoolFn =
                load_sym(&lib, b"vkCreateCommandPool\0")?;
            let vk_destroy_command_pool: VkDestroyCommandPoolFn =
                load_sym(&lib, b"vkDestroyCommandPool\0")?;
            let vk_allocate_command_buffers: VkAllocateCommandBuffersFn =
                load_sym(&lib, b"vkAllocateCommandBuffers\0")?;
            let vk_begin_command_buffer: VkBeginCommandBufferFn =
                load_sym(&lib, b"vkBeginCommandBuffer\0")?;
            let vk_end_command_buffer: VkEndCommandBufferFn =
                load_sym(&lib, b"vkEndCommandBuffer\0")?;
            let vk_queue_submit: VkQueueSubmitFn = load_sym(&lib, b"vkQueueSubmit\0")?;
            let vk_queue_wait_idle: VkQueueWaitIdleFn = load_sym(&lib, b"vkQueueWaitIdle\0")?;
            let vk_create_fence: VkCreateFenceFn = load_sym(&lib, b"vkCreateFence\0")?;
            let vk_destroy_fence: VkDestroyFenceFn = load_sym(&lib, b"vkDestroyFence\0")?;
            let vk_wait_for_fences: VkWaitForFencesFn = load_sym(&lib, b"vkWaitForFences\0")?;
            let vk_create_buffer: VkCreateBufferFn = load_sym(&lib, b"vkCreateBuffer\0")?;
            let vk_destroy_buffer: VkDestroyBufferFn = load_sym(&lib, b"vkDestroyBuffer\0")?;
            let vk_get_buffer_memory_requirements: VkGetBufferMemoryRequirementsFn =
                load_sym(&lib, b"vkGetBufferMemoryRequirements\0")?;
            let vk_allocate_memory: VkAllocateMemoryFn = load_sym(&lib, b"vkAllocateMemory\0")?;
            let vk_free_memory: VkFreeMemoryFn = load_sym(&lib, b"vkFreeMemory\0")?;
            let vk_bind_buffer_memory: VkBindBufferMemoryFn =
                load_sym(&lib, b"vkBindBufferMemory\0")?;
            let vk_map_memory: VkMapMemoryFn = load_sym(&lib, b"vkMapMemory\0")?;
            let vk_unmap_memory: VkUnmapMemoryFn = load_sym(&lib, b"vkUnmapMemory\0")?;
            let vk_create_image: VkCreateImageFn = load_sym(&lib, b"vkCreateImage\0")?;
            let vk_destroy_image: VkDestroyImageFn = load_sym(&lib, b"vkDestroyImage\0")?;
            let vk_get_image_memory_requirements: VkGetImageMemoryRequirementsFn =
                load_sym(&lib, b"vkGetImageMemoryRequirements\0")?;
            let vk_bind_image_memory: VkBindImageMemoryFn =
                load_sym(&lib, b"vkBindImageMemory\0")?;
            let vk_create_image_view: VkCreateImageViewFn =
                load_sym(&lib, b"vkCreateImageView\0")?;
            let vk_destroy_image_view: VkDestroyImageViewFn =
                load_sym(&lib, b"vkDestroyImageView\0")?;
            let vk_create_sampler: VkCreateSamplerFn = load_sym(&lib, b"vkCreateSampler\0")?;
            let vk_destroy_sampler: VkDestroySamplerFn = load_sym(&lib, b"vkDestroySampler\0")?;
            let vk_create_render_pass: VkCreateRenderPassFn =
                load_sym(&lib, b"vkCreateRenderPass\0")?;
            let vk_destroy_render_pass: VkDestroyRenderPassFn =
                load_sym(&lib, b"vkDestroyRenderPass\0")?;
            let vk_create_pipeline_layout: VkCreatePipelineLayoutFn =
                load_sym(&lib, b"vkCreatePipelineLayout\0")?;
            let vk_destroy_pipeline_layout: VkDestroyPipelineLayoutFn =
                load_sym(&lib, b"vkDestroyPipelineLayout\0")?;
            let vk_create_descriptor_set_layout: VkCreateDescriptorSetLayoutFn =
                load_sym(&lib, b"vkCreateDescriptorSetLayout\0")?;
            let vk_destroy_descriptor_set_layout: VkDestroyDescriptorSetLayoutFn =
                load_sym(&lib, b"vkDestroyDescriptorSetLayout\0")?;
            let vk_cmd_bind_pipeline: VkCmdBindPipelineFn =
                load_sym(&lib, b"vkCmdBindPipeline\0")?;
            let vk_cmd_draw: VkCmdDrawFn = load_sym(&lib, b"vkCmdDraw\0")?;
            let vk_cmd_draw_indexed: VkCmdDrawIndexedFn = load_sym(&lib, b"vkCmdDrawIndexed\0")?;
            let vk_cmd_dispatch: VkCmdDispatchFn = load_sym(&lib, b"vkCmdDispatch\0")?;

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
                vk_create_command_pool,
                vk_destroy_command_pool,
                vk_allocate_command_buffers,
                vk_begin_command_buffer,
                vk_end_command_buffer,
                vk_queue_submit,
                vk_queue_wait_idle,
                vk_create_fence,
                vk_destroy_fence,
                vk_wait_for_fences,
                vk_create_buffer,
                vk_destroy_buffer,
                vk_get_buffer_memory_requirements,
                vk_allocate_memory,
                vk_free_memory,
                vk_bind_buffer_memory,
                vk_map_memory,
                vk_unmap_memory,
                vk_create_image,
                vk_destroy_image,
                vk_get_image_memory_requirements,
                vk_bind_image_memory,
                vk_create_image_view,
                vk_destroy_image_view,
                vk_create_sampler,
                vk_destroy_sampler,
                vk_create_render_pass,
                vk_destroy_render_pass,
                vk_create_pipeline_layout,
                vk_destroy_pipeline_layout,
                vk_create_descriptor_set_layout,
                vk_destroy_descriptor_set_layout,
                vk_cmd_bind_pipeline,
                vk_cmd_draw,
                vk_cmd_draw_indexed,
                vk_cmd_dispatch,
                instances: HashMap::new(),
                phys_devs: HashMap::new(),
                devices: HashMap::new(),
                queues: HashMap::new(),
                shader_modules: HashMap::new(),
                cmd_pools: HashMap::new(),
                cmd_buffers: HashMap::new(),
                fences: HashMap::new(),
                buffers: HashMap::new(),
                memories: HashMap::new(),
                images: HashMap::new(),
                image_views: HashMap::new(),
                samplers: HashMap::new(),
                render_passes: HashMap::new(),
                pipeline_layouts: HashMap::new(),
                descriptor_set_layouts: HashMap::new(),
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
        let stale_fences: Vec<u64> = self
            .fences
            .iter()
            .filter_map(|(&fh, &(dh, _))| if dh == dev_handle { Some(fh) } else { None })
            .collect();
        for fh in stale_fences {
            if let Some((_, raw_fence)) = self.fences.remove(&fh) {
                unsafe { (self.vk_destroy_fence)(raw_dev, raw_fence, ptr::null()) };
            }
        }
        let stale_bufs: Vec<u64> = self
            .buffers
            .iter()
            .filter_map(|(&bh, &(dh, _))| if dh == dev_handle { Some(bh) } else { None })
            .collect();
        for bh in stale_bufs {
            if let Some((_, raw_buf)) = self.buffers.remove(&bh) {
                unsafe { (self.vk_destroy_buffer)(raw_dev, raw_buf, ptr::null()) };
            }
        }
        let stale_pl: Vec<u64> = self
            .pipeline_layouts
            .iter()
            .filter_map(|(&h, &(dh, _))| if dh == dev_handle { Some(h) } else { None })
            .collect();
        for h in stale_pl {
            if let Some((_, raw)) = self.pipeline_layouts.remove(&h) {
                unsafe { (self.vk_destroy_pipeline_layout)(raw_dev, raw, ptr::null()) };
            }
        }
        let stale_dsl: Vec<u64> = self
            .descriptor_set_layouts
            .iter()
            .filter_map(|(&h, &(dh, _))| if dh == dev_handle { Some(h) } else { None })
            .collect();
        for h in stale_dsl {
            if let Some((_, raw)) = self.descriptor_set_layouts.remove(&h) {
                unsafe { (self.vk_destroy_descriptor_set_layout)(raw_dev, raw, ptr::null()) };
            }
        }
        let stale_rp: Vec<u64> = self
            .render_passes
            .iter()
            .filter_map(|(&h, &(dh, _))| if dh == dev_handle { Some(h) } else { None })
            .collect();
        for h in stale_rp {
            if let Some((_, raw)) = self.render_passes.remove(&h) {
                unsafe { (self.vk_destroy_render_pass)(raw_dev, raw, ptr::null()) };
            }
        }
        let stale_samp: Vec<u64> = self
            .samplers
            .iter()
            .filter_map(|(&h, &(dh, _))| if dh == dev_handle { Some(h) } else { None })
            .collect();
        for h in stale_samp {
            if let Some((_, raw)) = self.samplers.remove(&h) {
                unsafe { (self.vk_destroy_sampler)(raw_dev, raw, ptr::null()) };
            }
        }
        let stale_iv: Vec<u64> = self
            .image_views
            .iter()
            .filter_map(|(&h, &(dh, _))| if dh == dev_handle { Some(h) } else { None })
            .collect();
        for h in stale_iv {
            if let Some((_, raw)) = self.image_views.remove(&h) {
                unsafe { (self.vk_destroy_image_view)(raw_dev, raw, ptr::null()) };
            }
        }
        let stale_imgs: Vec<u64> = self
            .images
            .iter()
            .filter_map(|(&h, &(dh, _))| if dh == dev_handle { Some(h) } else { None })
            .collect();
        for h in stale_imgs {
            if let Some((_, raw)) = self.images.remove(&h) {
                unsafe { (self.vk_destroy_image)(raw_dev, raw, ptr::null()) };
            }
        }
        let stale_mems: Vec<u64> = self
            .memories
            .iter()
            .filter_map(|(&mh, &(dh, _))| if dh == dev_handle { Some(mh) } else { None })
            .collect();
        for mh in stale_mems {
            if let Some((_, raw_mem)) = self.memories.remove(&mh) {
                unsafe { (self.vk_free_memory)(raw_dev, raw_mem, ptr::null()) };
            }
        }
        self.cmd_buffers.retain(|_, &mut (dh, _, _)| dh != dev_handle);
        let stale_pools: Vec<u64> = self
            .cmd_pools
            .iter()
            .filter_map(|(&ph, &(dh, _))| if dh == dev_handle { Some(ph) } else { None })
            .collect();
        for ph in stale_pools {
            if let Some((_, raw_pool)) = self.cmd_pools.remove(&ph) {
                unsafe { (self.vk_destroy_command_pool)(raw_dev, raw_pool, ptr::null()) };
            }
        }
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

    pub fn create_command_pool(
        &mut self,
        dev_handle: u64,
        queue_family_index: u32,
    ) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let ci = VkCommandPoolCreateInfo {
            s_type: VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
            p_next: ptr::null(),
            flags: VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT,
            queue_family_index,
        };
        let mut raw_pool: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_command_pool)(raw_dev, &ci, ptr::null(), &mut raw_pool) };
        if rc != VK_SUCCESS || raw_pool.is_null() {
            bail!("vkCreateCommandPool failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.cmd_pools.insert(h, (dev_handle, raw_pool));
        Ok(h)
    }

    pub fn destroy_command_pool(&mut self, dev_handle: u64, pool_handle: u64) {
        let Some(&(owner_dev, _)) = self.cmd_pools.get(&pool_handle) else {
            return;
        };
        if owner_dev != dev_handle {
            return;
        }
        self.cmd_buffers.retain(|_, &mut (_, ph, _)| ph != pool_handle);
        if let (Some((_, raw_pool)), Some(&raw_dev)) =
            (self.cmd_pools.remove(&pool_handle), self.devices.get(&dev_handle))
        {
            unsafe { (self.vk_destroy_command_pool)(raw_dev, raw_pool, ptr::null()) };
        }
    }

    pub fn allocate_command_buffer(
        &mut self,
        dev_handle: u64,
        pool_handle: u64,
    ) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let Some(&(owner_dev, raw_pool)) = self.cmd_pools.get(&pool_handle) else {
            bail!("unknown VkCommandPool handle {pool_handle:#x}");
        };
        if owner_dev != dev_handle {
            bail!("VkCommandPool {pool_handle:#x} does not belong to VkDevice {dev_handle:#x}");
        }
        let ai = VkCommandBufferAllocateInfo {
            s_type: VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
            p_next: ptr::null(),
            command_pool: raw_pool,
            level: VK_COMMAND_BUFFER_LEVEL_PRIMARY,
            command_buffer_count: 1,
        };
        let mut raw_cb: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_allocate_command_buffers)(raw_dev, &ai, &mut raw_cb) };
        if rc != VK_SUCCESS || raw_cb.is_null() {
            bail!("vkAllocateCommandBuffers failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.cmd_buffers.insert(h, (dev_handle, pool_handle, raw_cb));
        Ok(h)
    }

    pub fn begin_command_buffer(&mut self, cb_handle: u64) -> Result<()> {
        let Some(&(_, _, raw_cb)) = self.cmd_buffers.get(&cb_handle) else {
            bail!("unknown VkCommandBuffer handle {cb_handle:#x}");
        };
        let bi = VkCommandBufferBeginInfo {
            s_type: VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
            p_next: ptr::null(),
            flags: 0,
            p_inheritance_info: ptr::null(),
        };
        let rc = unsafe { (self.vk_begin_command_buffer)(raw_cb, &bi) };
        if rc != VK_SUCCESS {
            bail!("vkBeginCommandBuffer failed (VkResult={rc})");
        }
        Ok(())
    }

    pub fn end_command_buffer(&mut self, cb_handle: u64) -> Result<()> {
        let Some(&(_, _, raw_cb)) = self.cmd_buffers.get(&cb_handle) else {
            bail!("unknown VkCommandBuffer handle {cb_handle:#x}");
        };
        let rc = unsafe { (self.vk_end_command_buffer)(raw_cb) };
        if rc != VK_SUCCESS {
            bail!("vkEndCommandBuffer failed (VkResult={rc})");
        }
        Ok(())
    }

    pub fn queue_submit_empty(
        &mut self,
        queue_handle: u64,
        cb_handle: Option<u64>,
        fence_handle: Option<u64>,
    ) -> Result<()> {
        let Some(&raw_queue) = self.queues.get(&queue_handle) else {
            bail!("unknown VkQueue handle {queue_handle:#x}");
        };
        let raw_cb_opt = match cb_handle {
            Some(ch) => {
                let Some(&(_, _, raw_cb)) = self.cmd_buffers.get(&ch) else {
                    bail!("unknown VkCommandBuffer handle {ch:#x}");
                };
                Some(raw_cb)
            }
            None => None,
        };
        let raw_fence = match fence_handle {
            Some(fh) => {
                let Some(&(_, rf)) = self.fences.get(&fh) else {
                    bail!("unknown VkFence handle {fh:#x}");
                };
                rf
            }
            None => ptr::null_mut(),
        };
        let cb_arr: [*mut c_void; 1] = [raw_cb_opt.unwrap_or(ptr::null_mut())];
        let (cb_count, cb_ptr) = if raw_cb_opt.is_some() {
            (1u32, cb_arr.as_ptr())
        } else {
            (0u32, ptr::null())
        };
        let si = VkSubmitInfo {
            s_type: VK_STRUCTURE_TYPE_SUBMIT_INFO,
            p_next: ptr::null(),
            wait_semaphore_count: 0,
            p_wait_semaphores: ptr::null(),
            p_wait_dst_stage_mask: ptr::null(),
            command_buffer_count: cb_count,
            p_command_buffers: cb_ptr,
            signal_semaphore_count: 0,
            p_signal_semaphores: ptr::null(),
        };
        let rc = unsafe { (self.vk_queue_submit)(raw_queue, 1, &si, raw_fence) };
        if rc != VK_SUCCESS {
            bail!("vkQueueSubmit failed (VkResult={rc})");
        }
        Ok(())
    }

    pub fn queue_wait_idle(&self, queue_handle: u64) -> Result<()> {
        let Some(&raw_queue) = self.queues.get(&queue_handle) else {
            bail!("unknown VkQueue handle {queue_handle:#x}");
        };
        let rc = unsafe { (self.vk_queue_wait_idle)(raw_queue) };
        if rc != VK_SUCCESS {
            bail!("vkQueueWaitIdle failed (VkResult={rc})");
        }
        Ok(())
    }

    pub fn create_fence(&mut self, dev_handle: u64, signaled: bool) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let ci = VkFenceCreateInfo {
            s_type: VK_STRUCTURE_TYPE_FENCE_CREATE_INFO,
            p_next: ptr::null(),
            flags: if signaled { VK_FENCE_CREATE_SIGNALED_BIT } else { 0 },
        };
        let mut raw_fence: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_fence)(raw_dev, &ci, ptr::null(), &mut raw_fence) };
        if rc != VK_SUCCESS || raw_fence.is_null() {
            bail!("vkCreateFence failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.fences.insert(h, (dev_handle, raw_fence));
        Ok(h)
    }

    pub fn destroy_fence(&mut self, dev_handle: u64, fence_handle: u64) {
        let Some(&(owner_dev, _)) = self.fences.get(&fence_handle) else {
            return;
        };
        if owner_dev != dev_handle {
            return;
        }
        if let (Some((_, raw_fence)), Some(&raw_dev)) =
            (self.fences.remove(&fence_handle), self.devices.get(&dev_handle))
        {
            unsafe { (self.vk_destroy_fence)(raw_dev, raw_fence, ptr::null()) };
        }
    }

    pub fn wait_for_fence(
        &self,
        dev_handle: u64,
        fence_handle: u64,
        timeout_ns: u64,
    ) -> Result<()> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let Some(&(owner_dev, raw_fence)) = self.fences.get(&fence_handle) else {
            bail!("unknown VkFence handle {fence_handle:#x}");
        };
        if owner_dev != dev_handle {
            bail!("VkFence {fence_handle:#x} does not belong to VkDevice {dev_handle:#x}");
        }
        let fences = [raw_fence];
        let rc = unsafe { (self.vk_wait_for_fences)(raw_dev, 1, fences.as_ptr(), 1, timeout_ns) };
        if rc != VK_SUCCESS {
            bail!("vkWaitForFences failed (VkResult={rc})");
        }
        Ok(())
    }

    pub fn create_buffer(&mut self, dev_handle: u64, size: u64, usage: u32) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let ci = VkBufferCreateInfo {
            s_type: VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            size,
            usage,
            sharing_mode: VK_SHARING_MODE_EXCLUSIVE,
            queue_family_index_count: 0,
            p_queue_family_indices: ptr::null(),
        };
        let mut raw_buf: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_buffer)(raw_dev, &ci, ptr::null(), &mut raw_buf) };
        if rc != VK_SUCCESS || raw_buf.is_null() {
            bail!("vkCreateBuffer failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.buffers.insert(h, (dev_handle, raw_buf));
        Ok(h)
    }

    pub fn destroy_buffer(&mut self, dev_handle: u64, buf_handle: u64) {
        let Some(&(owner_dev, _)) = self.buffers.get(&buf_handle) else {
            return;
        };
        if owner_dev != dev_handle {
            return;
        }
        if let (Some((_, raw_buf)), Some(&raw_dev)) =
            (self.buffers.remove(&buf_handle), self.devices.get(&dev_handle))
        {
            unsafe { (self.vk_destroy_buffer)(raw_dev, raw_buf, ptr::null()) };
        }
    }

    pub fn get_buffer_memory_requirements(
        &self,
        dev_handle: u64,
        buf_handle: u64,
    ) -> Result<(u64, u64, u32)> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let Some(&(owner_dev, raw_buf)) = self.buffers.get(&buf_handle) else {
            bail!("unknown VkBuffer handle {buf_handle:#x}");
        };
        if owner_dev != dev_handle {
            bail!("VkBuffer {buf_handle:#x} does not belong to VkDevice {dev_handle:#x}");
        }
        let mut reqs = VkMemoryRequirements::default();
        unsafe { (self.vk_get_buffer_memory_requirements)(raw_dev, raw_buf, &mut reqs) };
        Ok((reqs.size, reqs.alignment, reqs.memory_type_bits))
    }

    pub fn allocate_memory(
        &mut self,
        dev_handle: u64,
        size: u64,
        memory_type_index: u32,
    ) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let ai = VkMemoryAllocateInfo {
            s_type: VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
            p_next: ptr::null(),
            allocation_size: size,
            memory_type_index,
        };
        let mut raw_mem: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_allocate_memory)(raw_dev, &ai, ptr::null(), &mut raw_mem) };
        if rc != VK_SUCCESS || raw_mem.is_null() {
            bail!("vkAllocateMemory failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.memories.insert(h, (dev_handle, raw_mem));
        Ok(h)
    }

    pub fn free_memory(&mut self, dev_handle: u64, mem_handle: u64) {
        let Some(&(owner_dev, _)) = self.memories.get(&mem_handle) else {
            return;
        };
        if owner_dev != dev_handle {
            return;
        }
        if let (Some((_, raw_mem)), Some(&raw_dev)) =
            (self.memories.remove(&mem_handle), self.devices.get(&dev_handle))
        {
            unsafe { (self.vk_free_memory)(raw_dev, raw_mem, ptr::null()) };
        }
    }

    pub fn bind_buffer_memory(
        &mut self,
        dev_handle: u64,
        buf_handle: u64,
        mem_handle: u64,
        offset: u64,
    ) -> Result<()> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let Some(&(buf_dev, raw_buf)) = self.buffers.get(&buf_handle) else {
            bail!("unknown VkBuffer handle {buf_handle:#x}");
        };
        if buf_dev != dev_handle {
            bail!("VkBuffer {buf_handle:#x} does not belong to VkDevice {dev_handle:#x}");
        }
        let Some(&(mem_dev, raw_mem)) = self.memories.get(&mem_handle) else {
            bail!("unknown VkDeviceMemory handle {mem_handle:#x}");
        };
        if mem_dev != dev_handle {
            bail!("VkDeviceMemory {mem_handle:#x} does not belong to VkDevice {dev_handle:#x}");
        }
        let rc = unsafe { (self.vk_bind_buffer_memory)(raw_dev, raw_buf, raw_mem, offset) };
        if rc != VK_SUCCESS {
            bail!("vkBindBufferMemory failed (VkResult={rc})");
        }
        Ok(())
    }

    pub fn map_memory_write(
        &self,
        dev_handle: u64,
        mem_handle: u64,
        offset: u64,
        data: &[u8],
    ) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let Some(&(mem_dev, raw_mem)) = self.memories.get(&mem_handle) else {
            bail!("unknown VkDeviceMemory handle {mem_handle:#x}");
        };
        if mem_dev != dev_handle {
            bail!("VkDeviceMemory {mem_handle:#x} does not belong to VkDevice {dev_handle:#x}");
        }
        let mut mapped: *mut c_void = ptr::null_mut();
        let rc = unsafe {
            (self.vk_map_memory)(raw_dev, raw_mem, offset, data.len() as u64, 0, &mut mapped)
        };
        if rc != VK_SUCCESS || mapped.is_null() {
            bail!("vkMapMemory failed (VkResult={rc})");
        }
        unsafe {
            ptr::copy_nonoverlapping(data.as_ptr(), mapped as *mut u8, data.len());
            (self.vk_unmap_memory)(raw_dev, raw_mem);
        }
        Ok(())
    }

    pub fn map_memory_read(
        &self,
        dev_handle: u64,
        mem_handle: u64,
        offset: u64,
        len: usize,
    ) -> Result<Vec<u8>> {
        if len == 0 {
            return Ok(Vec::new());
        }
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let Some(&(mem_dev, raw_mem)) = self.memories.get(&mem_handle) else {
            bail!("unknown VkDeviceMemory handle {mem_handle:#x}");
        };
        if mem_dev != dev_handle {
            bail!("VkDeviceMemory {mem_handle:#x} does not belong to VkDevice {dev_handle:#x}");
        }
        let mut mapped: *mut c_void = ptr::null_mut();
        let rc =
            unsafe { (self.vk_map_memory)(raw_dev, raw_mem, offset, len as u64, 0, &mut mapped) };
        if rc != VK_SUCCESS || mapped.is_null() {
            bail!("vkMapMemory failed (VkResult={rc})");
        }
        let mut out = vec![0u8; len];
        unsafe {
            ptr::copy_nonoverlapping(mapped as *const u8, out.as_mut_ptr(), len);
            (self.vk_unmap_memory)(raw_dev, raw_mem);
        }
        Ok(out)
    }

    pub fn create_image_2d(
        &mut self,
        dev_handle: u64,
        width: u32,
        height: u32,
        format: u32,
        usage: u32,
    ) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let ci = VkImageCreateInfo {
            s_type: VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            image_type: VK_IMAGE_TYPE_2D,
            format,
            extent: VkExtent3D {
                width,
                height,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: VK_SAMPLE_COUNT_1_BIT,
            tiling: VK_IMAGE_TILING_OPTIMAL,
            usage,
            sharing_mode: VK_SHARING_MODE_EXCLUSIVE,
            queue_family_index_count: 0,
            p_queue_family_indices: ptr::null(),
            initial_layout: VK_IMAGE_LAYOUT_UNDEFINED,
        };
        let mut raw_img: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_image)(raw_dev, &ci, ptr::null(), &mut raw_img) };
        if rc != VK_SUCCESS || raw_img.is_null() {
            bail!("vkCreateImage failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.images.insert(h, (dev_handle, raw_img));
        Ok(h)
    }

    pub fn destroy_image(&mut self, dev_handle: u64, img_handle: u64) {
        let Some(&(owner_dev, _)) = self.images.get(&img_handle) else {
            return;
        };
        if owner_dev != dev_handle {
            return;
        }
        if let (Some((_, raw_img)), Some(&raw_dev)) =
            (self.images.remove(&img_handle), self.devices.get(&dev_handle))
        {
            unsafe { (self.vk_destroy_image)(raw_dev, raw_img, ptr::null()) };
        }
    }

    pub fn create_sampler(&mut self, dev_handle: u64) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let ci = VkSamplerCreateInfo {
            s_type: VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            mag_filter: 1,
            min_filter: 1,
            mipmap_mode: 1,
            address_mode_u: 0,
            address_mode_v: 0,
            address_mode_w: 0,
            mip_lod_bias: 0.0,
            anisotropy_enable: 0,
            max_anisotropy: 1.0,
            compare_enable: 0,
            compare_op: 0,
            min_lod: 0.0,
            max_lod: 0.0,
            border_color: 0,
            unnormalized_coordinates: 0,
        };
        let mut raw_samp: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_sampler)(raw_dev, &ci, ptr::null(), &mut raw_samp) };
        if rc != VK_SUCCESS || raw_samp.is_null() {
            bail!("vkCreateSampler failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.samplers.insert(h, (dev_handle, raw_samp));
        Ok(h)
    }

    pub fn destroy_sampler(&mut self, dev_handle: u64, samp_handle: u64) {
        let Some(&(owner_dev, _)) = self.samplers.get(&samp_handle) else {
            return;
        };
        if owner_dev != dev_handle {
            return;
        }
        if let (Some((_, raw_samp)), Some(&raw_dev)) =
            (self.samplers.remove(&samp_handle), self.devices.get(&dev_handle))
        {
            unsafe { (self.vk_destroy_sampler)(raw_dev, raw_samp, ptr::null()) };
        }
    }

    pub fn create_simple_render_pass(
        &mut self,
        dev_handle: u64,
        color_format: u32,
    ) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let attachment = VkAttachmentDescription {
            flags: 0,
            format: color_format,
            samples: VK_SAMPLE_COUNT_1_BIT,
            load_op: VK_ATTACHMENT_LOAD_OP_CLEAR,
            store_op: VK_ATTACHMENT_STORE_OP_STORE,
            stencil_load_op: VK_ATTACHMENT_LOAD_OP_DONT_CARE,
            stencil_store_op: VK_ATTACHMENT_STORE_OP_DONT_CARE,
            initial_layout: VK_IMAGE_LAYOUT_UNDEFINED,
            final_layout: VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        };
        let color_ref = VkAttachmentReference {
            attachment: 0,
            layout: VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        };
        let subpass = VkSubpassDescription {
            flags: 0,
            pipeline_bind_point: VK_PIPELINE_BIND_POINT_GRAPHICS,
            input_attachment_count: 0,
            p_input_attachments: ptr::null(),
            color_attachment_count: 1,
            p_color_attachments: &color_ref,
            p_resolve_attachments: ptr::null(),
            p_depth_stencil_attachment: ptr::null(),
            preserve_attachment_count: 0,
            p_preserve_attachments: ptr::null(),
        };
        let ci = VkRenderPassCreateInfo {
            s_type: VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            attachment_count: 1,
            p_attachments: &attachment,
            subpass_count: 1,
            p_subpasses: &subpass,
            dependency_count: 0,
            p_dependencies: ptr::null(),
        };
        let mut raw_rp: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_render_pass)(raw_dev, &ci, ptr::null(), &mut raw_rp) };
        if rc != VK_SUCCESS || raw_rp.is_null() {
            bail!("vkCreateRenderPass failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.render_passes.insert(h, (dev_handle, raw_rp));
        Ok(h)
    }

    pub fn destroy_render_pass(&mut self, dev_handle: u64, rp_handle: u64) {
        let Some(&(owner_dev, _)) = self.render_passes.get(&rp_handle) else {
            return;
        };
        if owner_dev != dev_handle {
            return;
        }
        if let (Some((_, raw_rp)), Some(&raw_dev)) =
            (self.render_passes.remove(&rp_handle), self.devices.get(&dev_handle))
        {
            unsafe { (self.vk_destroy_render_pass)(raw_dev, raw_rp, ptr::null()) };
        }
    }

    pub fn create_descriptor_set_layout(&mut self, dev_handle: u64) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let ci = VkDescriptorSetLayoutCreateInfo {
            s_type: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            binding_count: 0,
            p_bindings: ptr::null(),
        };
        let mut raw_dsl: *mut c_void = ptr::null_mut();
        let rc = unsafe {
            (self.vk_create_descriptor_set_layout)(raw_dev, &ci, ptr::null(), &mut raw_dsl)
        };
        if rc != VK_SUCCESS || raw_dsl.is_null() {
            bail!("vkCreateDescriptorSetLayout failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.descriptor_set_layouts.insert(h, (dev_handle, raw_dsl));
        Ok(h)
    }

    pub fn destroy_descriptor_set_layout(&mut self, dev_handle: u64, dsl_handle: u64) {
        let Some(&(owner_dev, _)) = self.descriptor_set_layouts.get(&dsl_handle) else {
            return;
        };
        if owner_dev != dev_handle {
            return;
        }
        if let (Some((_, raw_dsl)), Some(&raw_dev)) = (
            self.descriptor_set_layouts.remove(&dsl_handle),
            self.devices.get(&dev_handle),
        ) {
            unsafe { (self.vk_destroy_descriptor_set_layout)(raw_dev, raw_dsl, ptr::null()) };
        }
    }

    pub fn create_pipeline_layout(
        &mut self,
        dev_handle: u64,
        dsl_handles: &[u64],
    ) -> Result<u64> {
        let Some(&raw_dev) = self.devices.get(&dev_handle) else {
            bail!("unknown VkDevice handle {dev_handle:#x}");
        };
        let mut raw_dsls = Vec::with_capacity(dsl_handles.len());
        for &dh in dsl_handles {
            let Some(&(owner_dev, raw_dsl)) = self.descriptor_set_layouts.get(&dh) else {
                bail!("unknown VkDescriptorSetLayout handle {dh:#x}");
            };
            if owner_dev != dev_handle {
                bail!("VkDescriptorSetLayout {dh:#x} does not belong to VkDevice {dev_handle:#x}");
            }
            raw_dsls.push(raw_dsl);
        }
        let ci = VkPipelineLayoutCreateInfo {
            s_type: VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            set_layout_count: raw_dsls.len() as u32,
            p_set_layouts: if raw_dsls.is_empty() {
                ptr::null()
            } else {
                raw_dsls.as_ptr()
            },
            push_constant_range_count: 0,
            p_push_constant_ranges: ptr::null(),
        };
        let mut raw_pl: *mut c_void = ptr::null_mut();
        let rc =
            unsafe { (self.vk_create_pipeline_layout)(raw_dev, &ci, ptr::null(), &mut raw_pl) };
        if rc != VK_SUCCESS || raw_pl.is_null() {
            bail!("vkCreatePipelineLayout failed (VkResult={rc})");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.pipeline_layouts.insert(h, (dev_handle, raw_pl));
        Ok(h)
    }

    pub fn destroy_pipeline_layout(&mut self, dev_handle: u64, pl_handle: u64) {
        let Some(&(owner_dev, _)) = self.pipeline_layouts.get(&pl_handle) else {
            return;
        };
        if owner_dev != dev_handle {
            return;
        }
        if let (Some((_, raw_pl)), Some(&raw_dev)) = (
            self.pipeline_layouts.remove(&pl_handle),
            self.devices.get(&dev_handle),
        ) {
            unsafe { (self.vk_destroy_pipeline_layout)(raw_dev, raw_pl, ptr::null()) };
        }
    }

    pub fn cmd_draw(
        &self,
        cb_handle: u64,
        vertex_count: u32,
        instance_count: u32,
        first_vertex: u32,
        first_instance: u32,
    ) -> Result<()> {
        let Some(&(_, _, raw_cb)) = self.cmd_buffers.get(&cb_handle) else {
            bail!("unknown VkCommandBuffer handle {cb_handle:#x}");
        };
        unsafe {
            (self.vk_cmd_draw)(
                raw_cb,
                vertex_count,
                instance_count,
                first_vertex,
                first_instance,
            )
        };
        Ok(())
    }

    pub fn cmd_draw_indexed(
        &self,
        cb_handle: u64,
        index_count: u32,
        instance_count: u32,
        first_index: u32,
        vertex_offset: i32,
        first_instance: u32,
    ) -> Result<()> {
        let Some(&(_, _, raw_cb)) = self.cmd_buffers.get(&cb_handle) else {
            bail!("unknown VkCommandBuffer handle {cb_handle:#x}");
        };
        unsafe {
            (self.vk_cmd_draw_indexed)(
                raw_cb,
                index_count,
                instance_count,
                first_index,
                vertex_offset,
                first_instance,
            )
        };
        Ok(())
    }

    pub fn cmd_dispatch(&self, cb_handle: u64, gx: u32, gy: u32, gz: u32) -> Result<()> {
        let Some(&(_, _, raw_cb)) = self.cmd_buffers.get(&cb_handle) else {
            bail!("unknown VkCommandBuffer handle {cb_handle:#x}");
        };
        unsafe { (self.vk_cmd_dispatch)(raw_cb, gx, gy, gz) };
        Ok(())
    }
}

impl Drop for VulkanHostBridge {
    fn drop(&mut self) {
        let fences: Vec<(u64, *mut c_void)> = self.fences.drain().map(|(_, v)| v).collect();
        for (dev_handle, raw_fence) in fences {
            if let Some(&raw_dev) = self.devices.get(&dev_handle) {
                unsafe { (self.vk_destroy_fence)(raw_dev, raw_fence, ptr::null()) };
            }
        }
        let pls: Vec<(u64, *mut c_void)> = self.pipeline_layouts.drain().map(|(_, v)| v).collect();
        for (dev_handle, raw_pl) in pls {
            if let Some(&raw_dev) = self.devices.get(&dev_handle) {
                unsafe { (self.vk_destroy_pipeline_layout)(raw_dev, raw_pl, ptr::null()) };
            }
        }
        let dsls: Vec<(u64, *mut c_void)> =
            self.descriptor_set_layouts.drain().map(|(_, v)| v).collect();
        for (dev_handle, raw_dsl) in dsls {
            if let Some(&raw_dev) = self.devices.get(&dev_handle) {
                unsafe { (self.vk_destroy_descriptor_set_layout)(raw_dev, raw_dsl, ptr::null()) };
            }
        }
        let rps: Vec<(u64, *mut c_void)> = self.render_passes.drain().map(|(_, v)| v).collect();
        for (dev_handle, raw_rp) in rps {
            if let Some(&raw_dev) = self.devices.get(&dev_handle) {
                unsafe { (self.vk_destroy_render_pass)(raw_dev, raw_rp, ptr::null()) };
            }
        }
        let samps: Vec<(u64, *mut c_void)> = self.samplers.drain().map(|(_, v)| v).collect();
        for (dev_handle, raw_samp) in samps {
            if let Some(&raw_dev) = self.devices.get(&dev_handle) {
                unsafe { (self.vk_destroy_sampler)(raw_dev, raw_samp, ptr::null()) };
            }
        }
        let ivs: Vec<(u64, *mut c_void)> = self.image_views.drain().map(|(_, v)| v).collect();
        for (dev_handle, raw_iv) in ivs {
            if let Some(&raw_dev) = self.devices.get(&dev_handle) {
                unsafe { (self.vk_destroy_image_view)(raw_dev, raw_iv, ptr::null()) };
            }
        }
        let imgs: Vec<(u64, *mut c_void)> = self.images.drain().map(|(_, v)| v).collect();
        for (dev_handle, raw_img) in imgs {
            if let Some(&raw_dev) = self.devices.get(&dev_handle) {
                unsafe { (self.vk_destroy_image)(raw_dev, raw_img, ptr::null()) };
            }
        }
        let buffers: Vec<(u64, *mut c_void)> = self.buffers.drain().map(|(_, v)| v).collect();
        for (dev_handle, raw_buf) in buffers {
            if let Some(&raw_dev) = self.devices.get(&dev_handle) {
                unsafe { (self.vk_destroy_buffer)(raw_dev, raw_buf, ptr::null()) };
            }
        }
        let memories: Vec<(u64, *mut c_void)> = self.memories.drain().map(|(_, v)| v).collect();
        for (dev_handle, raw_mem) in memories {
            if let Some(&raw_dev) = self.devices.get(&dev_handle) {
                unsafe { (self.vk_free_memory)(raw_dev, raw_mem, ptr::null()) };
            }
        }
        self.cmd_buffers.clear();
        let pools: Vec<(u64, *mut c_void)> = self.cmd_pools.drain().map(|(_, v)| v).collect();
        for (dev_handle, raw_pool) in pools {
            if let Some(&raw_dev) = self.devices.get(&dev_handle) {
                unsafe { (self.vk_destroy_command_pool)(raw_dev, raw_pool, ptr::null()) };
            }
        }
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
