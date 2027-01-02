// SPDX-License-Identifier: GPL-3.0-or-later
//! Real Vulkan 1.1+ host ICD bridge loaded dynamically via `libloading`.
//! Queries host `vulkan-1.dll` / `libvulkan.so.1` for instance version,
//! physical devices, and `VkPhysicalDeviceProperties` (raw 824-byte C ABI).

use anyhow::{bail, Context, Result};
use libloading::Library;
use std::collections::{HashMap, HashSet};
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
pub const VK_PHYSICAL_DEVICE_MEMORY_PROPERTIES_SIZE: usize = 520;
pub const VK_WHOLE_SIZE: u64 = u64::MAX;
pub const VK_QUEUE_FAMILY_IGNORED: u32 = 0xFFFF_FFFF;
pub const VK_TRUE: u32 = 1;
pub const VK_FALSE: u32 = 0;

// VkResult codes (Vulkan 1.0 core plus the common WSI/pool results).
pub const VK_NOT_READY: i32 = 1;
pub const VK_TIMEOUT: i32 = 2;
pub const VK_EVENT_SET: i32 = 3;
pub const VK_EVENT_RESET: i32 = 4;
pub const VK_INCOMPLETE: i32 = 5;
pub const VK_ERROR_OUT_OF_HOST_MEMORY: i32 = -1;
pub const VK_ERROR_OUT_OF_DEVICE_MEMORY: i32 = -2;
pub const VK_ERROR_INITIALIZATION_FAILED: i32 = -3;
pub const VK_ERROR_DEVICE_LOST: i32 = -4;
pub const VK_ERROR_MEMORY_MAP_FAILED: i32 = -5;
pub const VK_ERROR_LAYER_NOT_PRESENT: i32 = -6;
pub const VK_ERROR_EXTENSION_NOT_PRESENT: i32 = -7;
pub const VK_ERROR_FEATURE_NOT_PRESENT: i32 = -8;
pub const VK_ERROR_INCOMPATIBLE_DRIVER: i32 = -9;
pub const VK_ERROR_TOO_MANY_OBJECTS: i32 = -10;
pub const VK_ERROR_FORMAT_NOT_SUPPORTED: i32 = -11;
pub const VK_ERROR_FRAGMENTED_POOL: i32 = -12;
pub const VK_ERROR_UNKNOWN: i32 = -13;
pub const VK_ERROR_OUT_OF_POOL_MEMORY: i32 = -1000069000;
pub const VK_ERROR_INVALID_EXTERNAL_HANDLE: i32 = -1000072003;
pub const VK_ERROR_SURFACE_LOST_KHR: i32 = -1000000000;
pub const VK_ERROR_OUT_OF_DATE_KHR: i32 = -1000001004;
pub const VK_ERROR_VALIDATION_FAILED_EXT: i32 = -1000011001;

// Structure types used by the extended bridge.
pub const VK_STRUCTURE_TYPE_SUBMIT_INFO: u32 = 4;
pub const VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO: u32 = 5;
pub const VK_STRUCTURE_TYPE_FENCE_CREATE_INFO: u32 = 8;
pub const VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO: u32 = 9;
pub const VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO: u32 = 12;
pub const VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO: u32 = 14;
pub const VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO: u32 = 15;
pub const VK_IMAGE_VIEW_TYPE_2D: u32 = 1;
pub const VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO: u32 = 31;
pub const VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO: u32 = 32;
pub const VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO: u32 = 33;
pub const VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO: u32 = 34;
pub const VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET: u32 = 35;
pub const VK_STRUCTURE_TYPE_MEMORY_BARRIER: u32 = 44;
pub const VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER: u32 = 45;
pub const VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER: u32 = 46;
pub const VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO: u32 = 39;
pub const VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO: u32 = 40;
pub const VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO: u32 = 42;
pub const VK_STRUCTURE_TYPE_MAPPED_MEMORY_RANGE: u32 = 6;

// VkQueueFlagBits.
pub const VK_QUEUE_GRAPHICS_BIT: u32 = 0x0000_0001;
pub const VK_QUEUE_COMPUTE_BIT: u32 = 0x0000_0002;
pub const VK_QUEUE_TRANSFER_BIT: u32 = 0x0000_0004;
pub const VK_QUEUE_SPARSE_BINDING_BIT: u32 = 0x0000_0008;
pub const VK_QUEUE_PROTECTED_BIT: u32 = 0x0000_0010;
pub const VK_QUEUE_FLAG_BITS_ALL: u32 = 0x0000_001F;

// VkMemoryPropertyFlagBits / VkMemoryHeapFlagBits.
pub const VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT: u32 = 0x0000_0001;
pub const VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT: u32 = 0x0000_0002;
pub const VK_MEMORY_PROPERTY_HOST_COHERENT_BIT: u32 = 0x0000_0004;
pub const VK_MEMORY_PROPERTY_HOST_CACHED_BIT: u32 = 0x0000_0008;
pub const VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT: u32 = 0x0000_0010;
pub const VK_MEMORY_PROPERTY_PROTECTED_BIT: u32 = 0x0000_0020;
pub const VK_MEMORY_PROPERTY_FLAG_BITS_ALL: u32 = 0x0000_003F;
pub const VK_MEMORY_HEAP_DEVICE_LOCAL_BIT: u32 = 0x0000_0001;
pub const VK_MEMORY_HEAP_MULTI_INSTANCE_BIT: u32 = 0x0000_0002;

// VkBufferUsageFlagBits / VkImageUsageFlagBits.
pub const VK_BUFFER_USAGE_TRANSFER_SRC_BIT: u32 = 0x0000_0001;
pub const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
pub const VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT: u32 = 0x0000_0010;
pub const VK_BUFFER_USAGE_STORAGE_BUFFER_BIT: u32 = 0x0000_0020;
pub const VK_BUFFER_USAGE_INDEX_BUFFER_BIT: u32 = 0x0000_0040;
pub const VK_BUFFER_USAGE_VERTEX_BUFFER_BIT: u32 = 0x0000_0080;
pub const VK_BUFFER_USAGE_INDIRECT_BUFFER_BIT: u32 = 0x0000_0100;
pub const VK_BUFFER_USAGE_FLAG_BITS_ALL: u32 = 0x0000_01FF;
pub const VK_IMAGE_USAGE_TRANSFER_SRC_BIT: u32 = 0x0000_0001;
pub const VK_IMAGE_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
pub const VK_IMAGE_USAGE_SAMPLED_BIT: u32 = 0x0000_0004;
pub const VK_IMAGE_USAGE_STORAGE_BIT: u32 = 0x0000_0008;
pub const VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT: u32 = 0x0000_0010;
pub const VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT: u32 = 0x0000_0020;
pub const VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT: u32 = 0x0000_0040;
pub const VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT: u32 = 0x0000_0080;
pub const VK_IMAGE_USAGE_FLAG_BITS_ALL: u32 = 0x0000_01FF;

// VkImageTiling / VkImageLayout.
pub const VK_IMAGE_TILING_OPTIMAL: u32 = 0;
pub const VK_IMAGE_TILING_LINEAR: u32 = 1;
pub const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;
pub const VK_IMAGE_LAYOUT_GENERAL: u32 = 1;
pub const VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL: u32 = 2;
pub const VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL: u32 = 3;
pub const VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL: u32 = 4;
pub const VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL: u32 = 5;
pub const VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL: u32 = 6;
pub const VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL: u32 = 7;
pub const VK_IMAGE_LAYOUT_PREINITIALIZED: u32 = 8;
pub const VK_IMAGE_LAYOUT_PRESENT_SRC_KHR: u32 = 1000001002;

// VkPipelineStageFlagBits / VkAccessFlagBits / VkDependencyFlagBits.
pub const VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT: u32 = 0x0000_0001;
pub const VK_PIPELINE_STAGE_DRAW_INDIRECT_BIT: u32 = 0x0000_0002;
pub const VK_PIPELINE_STAGE_VERTEX_INPUT_BIT: u32 = 0x0000_0004;
pub const VK_PIPELINE_STAGE_VERTEX_SHADER_BIT: u32 = 0x0000_0008;
pub const VK_PIPELINE_STAGE_TESSELLATION_CONTROL_SHADER_BIT: u32 = 0x0000_0010;
pub const VK_PIPELINE_STAGE_TESSELLATION_EVALUATION_SHADER_BIT: u32 = 0x0000_0020;
pub const VK_PIPELINE_STAGE_GEOMETRY_SHADER_BIT: u32 = 0x0000_0040;
pub const VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT: u32 = 0x0000_0080;
pub const VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT: u32 = 0x0000_0100;
pub const VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT: u32 = 0x0000_0200;
pub const VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT: u32 = 0x0000_0400;
pub const VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT: u32 = 0x0000_0800;
pub const VK_PIPELINE_STAGE_TRANSFER_BIT: u32 = 0x0000_1000;
pub const VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT: u32 = 0x0000_2000;
pub const VK_PIPELINE_STAGE_HOST_BIT: u32 = 0x0000_4000;
pub const VK_PIPELINE_STAGE_ALL_GRAPHICS_BIT: u32 = 0x0000_8000;
pub const VK_PIPELINE_STAGE_ALL_COMMANDS_BIT: u32 = 0x0001_0000;
pub const VK_PIPELINE_STAGE_FLAG_BITS_ALL: u32 = 0x0001_FFFF;
pub const VK_ACCESS_INDIRECT_COMMAND_READ_BIT: u32 = 0x0000_0001;
pub const VK_ACCESS_INDEX_READ_BIT: u32 = 0x0000_0002;
pub const VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT: u32 = 0x0000_0004;
pub const VK_ACCESS_UNIFORM_READ_BIT: u32 = 0x0000_0008;
pub const VK_ACCESS_INPUT_ATTACHMENT_READ_BIT: u32 = 0x0000_0010;
pub const VK_ACCESS_SHADER_READ_BIT: u32 = 0x0000_0020;
pub const VK_ACCESS_SHADER_WRITE_BIT: u32 = 0x0000_0040;
pub const VK_ACCESS_COLOR_ATTACHMENT_READ_BIT: u32 = 0x0000_0080;
pub const VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT: u32 = 0x0000_0100;
pub const VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT: u32 = 0x0000_0200;
pub const VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT: u32 = 0x0000_0400;
pub const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x0000_0800;
pub const VK_ACCESS_TRANSFER_WRITE_BIT: u32 = 0x0000_1000;
pub const VK_ACCESS_HOST_READ_BIT: u32 = 0x0000_2000;
pub const VK_ACCESS_HOST_WRITE_BIT: u32 = 0x0000_4000;
pub const VK_ACCESS_MEMORY_READ_BIT: u32 = 0x0000_8000;
pub const VK_ACCESS_MEMORY_WRITE_BIT: u32 = 0x0001_0000;
pub const VK_ACCESS_FLAG_BITS_ALL: u32 = 0x0001_FFFF;
pub const VK_DEPENDENCY_BY_REGION_BIT: u32 = 0x0000_0001;
pub const VK_DEPENDENCY_VIEW_LOCAL_BIT: u32 = 0x0000_0002;
pub const VK_DEPENDENCY_DEVICE_GROUP_BIT: u32 = 0x0000_0004;
pub const VK_DEPENDENCY_FLAG_BITS_ALL: u32 = 0x0000_0007;
pub const VK_IMAGE_ASPECT_COLOR_BIT: u32 = 0x0000_0001;
pub const VK_IMAGE_ASPECT_DEPTH_BIT: u32 = 0x0000_0002;
pub const VK_IMAGE_ASPECT_STENCIL_BIT: u32 = 0x0000_0004;
pub const VK_IMAGE_ASPECT_FLAG_BITS_ALL: u32 = 0x0000_0007;

// VkDescriptorType / sampler enums / command buffer enums / flags.
pub const VK_DESCRIPTOR_TYPE_SAMPLER: u32 = 0;
pub const VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER: u32 = 1;
pub const VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE: u32 = 2;
pub const VK_DESCRIPTOR_TYPE_STORAGE_IMAGE: u32 = 3;
pub const VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER: u32 = 4;
pub const VK_DESCRIPTOR_TYPE_STORAGE_TEXEL_BUFFER: u32 = 5;
pub const VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER: u32 = 6;
pub const VK_DESCRIPTOR_TYPE_STORAGE_BUFFER: u32 = 7;
pub const VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER_DYNAMIC: u32 = 8;
pub const VK_DESCRIPTOR_TYPE_STORAGE_BUFFER_DYNAMIC: u32 = 9;
pub const VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT: u32 = 10;
pub const VK_DESCRIPTOR_TYPE_MAX: u32 = 10;
pub const VK_SHADER_STAGE_VERTEX_BIT: u32 = 0x0000_0001;
pub const VK_SHADER_STAGE_TESSELLATION_CONTROL_BIT: u32 = 0x0000_0002;
pub const VK_SHADER_STAGE_TESSELLATION_EVALUATION_BIT: u32 = 0x0000_0004;
pub const VK_SHADER_STAGE_GEOMETRY_BIT: u32 = 0x0000_0008;
pub const VK_SHADER_STAGE_FRAGMENT_BIT: u32 = 0x0000_0010;
pub const VK_SHADER_STAGE_COMPUTE_BIT: u32 = 0x0000_0020;
pub const VK_SHADER_STAGE_ALL_GRAPHICS: u32 = 0x0000_001F;
pub const VK_SHADER_STAGE_ALL: u32 = 0x7FFF_FFFF;
pub const VK_SHADER_STAGE_FLAG_BITS_ALL: u32 = 0x7FFF_FFFF;
pub const VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT: u32 = 0x0000_0001;
pub const VK_DESCRIPTOR_POOL_CREATE_FLAG_BITS_ALL: u32 = 0x0000_0001;
pub const VK_COMMAND_POOL_CREATE_TRANSIENT_BIT: u32 = 0x0000_0001;
pub const VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT: u32 = 0x0000_0002;
pub const VK_COMMAND_POOL_CREATE_PROTECTED_BIT: u32 = 0x0000_0004;
pub const VK_COMMAND_POOL_CREATE_FLAG_BITS_ALL: u32 = 0x0000_0007;
pub const VK_COMMAND_BUFFER_LEVEL_PRIMARY: u32 = 0;
pub const VK_COMMAND_BUFFER_LEVEL_SECONDARY: u32 = 1;
pub const VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT: u32 = 0x0000_0001;
pub const VK_COMMAND_BUFFER_USAGE_RENDER_PASS_CONTINUE_BIT: u32 = 0x0000_0002;
pub const VK_COMMAND_BUFFER_USAGE_SIMULTANEOUS_USE_BIT: u32 = 0x0000_0004;
pub const VK_COMMAND_BUFFER_USAGE_FLAG_BITS_ALL: u32 = 0x0000_0007;
pub const VK_FENCE_CREATE_SIGNALED_BIT: u32 = 0x0000_0001;
pub const VK_FILTER_NEAREST: u32 = 0;
pub const VK_FILTER_LINEAR: u32 = 1;
pub const VK_SAMPLER_MIPMAP_MODE_NEAREST: u32 = 0;
pub const VK_SAMPLER_MIPMAP_MODE_LINEAR: u32 = 1;
pub const VK_SAMPLER_ADDRESS_MODE_REPEAT: u32 = 0;
pub const VK_SAMPLER_ADDRESS_MODE_MIRRORED_REPEAT: u32 = 1;
pub const VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE: u32 = 2;
pub const VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER: u32 = 3;
pub const VK_SAMPLER_ADDRESS_MODE_MIRROR_CLAMP_TO_EDGE: u32 = 4;
pub const VK_COMPARE_OP_NEVER: u32 = 0;
pub const VK_COMPARE_OP_LESS: u32 = 1;
pub const VK_COMPARE_OP_EQUAL: u32 = 2;
pub const VK_COMPARE_OP_LESS_OR_EQUAL: u32 = 3;
pub const VK_COMPARE_OP_GREATER: u32 = 4;
pub const VK_COMPARE_OP_NOT_EQUAL: u32 = 5;
pub const VK_COMPARE_OP_GREATER_OR_EQUAL: u32 = 6;
pub const VK_COMPARE_OP_ALWAYS: u32 = 7;
pub const VK_BORDER_COLOR_FLOAT_TRANSPARENT_BLACK: u32 = 0;
pub const VK_BORDER_COLOR_INT_TRANSPARENT_BLACK: u32 = 1;
pub const VK_BORDER_COLOR_FLOAT_OPAQUE_BLACK: u32 = 2;
pub const VK_BORDER_COLOR_INT_OPAQUE_BLACK: u32 = 3;
pub const VK_BORDER_COLOR_FLOAT_OPAQUE_WHITE: u32 = 4;
pub const VK_BORDER_COLOR_INT_OPAQUE_WHITE: u32 = 5;
pub const VK_BORDER_COLOR_MAX: u32 = 5;

// VkFormat values used by the software staging model.
pub const VK_FORMAT_UNDEFINED: u32 = 0;
pub const VK_FORMAT_R8_UNORM: u32 = 9;
pub const VK_FORMAT_R8G8_UNORM: u32 = 16;
pub const VK_FORMAT_R8G8B8A8_UNORM: u32 = 37;
pub const VK_FORMAT_R8G8B8A8_SRGB: u32 = 43;
pub const VK_FORMAT_B8G8R8A8_UNORM: u32 = 44;
pub const VK_FORMAT_B8G8R8A8_SRGB: u32 = 50;
pub const VK_FORMAT_R16G16B16A16_SFLOAT: u32 = 97;
pub const VK_FORMAT_R32_SFLOAT: u32 = 100;
pub const VK_FORMAT_R32G32B32A32_SFLOAT: u32 = 109;

/// Bytes per pixel for the formats the software staging model understands.
pub fn format_block_size(format: u32) -> Option<u32> {
    match format {
        VK_FORMAT_R8_UNORM => Some(1),
        VK_FORMAT_R8G8_UNORM => Some(2),
        VK_FORMAT_R8G8B8A8_UNORM
        | VK_FORMAT_R8G8B8A8_SRGB
        | VK_FORMAT_B8G8R8A8_UNORM
        | VK_FORMAT_B8G8R8A8_SRGB
        | VK_FORMAT_R32_SFLOAT => Some(4),
        VK_FORMAT_R16G16B16A16_SFLOAT => Some(8),
        VK_FORMAT_R32G32B32A32_SFLOAT => Some(16),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Error mapping
// ---------------------------------------------------------------------------

/// Coarse classification of a `VkResult` so callers can map failures onto
/// guest-visible `errno`-style codes without matching raw integers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VkErrorKind {
    Success,
    NotReady,
    Timeout,
    EventSet,
    EventReset,
    Incomplete,
    OutOfHostMemory,
    OutOfDeviceMemory,
    InitializationFailed,
    DeviceLost,
    MemoryMapFailed,
    LayerNotPresent,
    ExtensionNotPresent,
    FeatureNotPresent,
    IncompatibleDriver,
    TooManyObjects,
    FormatNotSupported,
    FragmentedPool,
    OutOfPoolMemory,
    InvalidExternalHandle,
    SurfaceLost,
    OutOfDate,
    ValidationFailed,
    Unknown(i32),
}

pub fn vk_result_kind(rc: i32) -> VkErrorKind {
    match rc {
        VK_SUCCESS => VkErrorKind::Success,
        VK_NOT_READY => VkErrorKind::NotReady,
        VK_TIMEOUT => VkErrorKind::Timeout,
        VK_EVENT_SET => VkErrorKind::EventSet,
        VK_EVENT_RESET => VkErrorKind::EventReset,
        VK_INCOMPLETE => VkErrorKind::Incomplete,
        VK_ERROR_OUT_OF_HOST_MEMORY => VkErrorKind::OutOfHostMemory,
        VK_ERROR_OUT_OF_DEVICE_MEMORY => VkErrorKind::OutOfDeviceMemory,
        VK_ERROR_INITIALIZATION_FAILED => VkErrorKind::InitializationFailed,
        VK_ERROR_DEVICE_LOST => VkErrorKind::DeviceLost,
        VK_ERROR_MEMORY_MAP_FAILED => VkErrorKind::MemoryMapFailed,
        VK_ERROR_LAYER_NOT_PRESENT => VkErrorKind::LayerNotPresent,
        VK_ERROR_EXTENSION_NOT_PRESENT => VkErrorKind::ExtensionNotPresent,
        VK_ERROR_FEATURE_NOT_PRESENT => VkErrorKind::FeatureNotPresent,
        VK_ERROR_INCOMPATIBLE_DRIVER => VkErrorKind::IncompatibleDriver,
        VK_ERROR_TOO_MANY_OBJECTS => VkErrorKind::TooManyObjects,
        VK_ERROR_FORMAT_NOT_SUPPORTED => VkErrorKind::FormatNotSupported,
        VK_ERROR_FRAGMENTED_POOL => VkErrorKind::FragmentedPool,
        VK_ERROR_OUT_OF_POOL_MEMORY => VkErrorKind::OutOfPoolMemory,
        VK_ERROR_INVALID_EXTERNAL_HANDLE => VkErrorKind::InvalidExternalHandle,
        VK_ERROR_SURFACE_LOST_KHR => VkErrorKind::SurfaceLost,
        VK_ERROR_OUT_OF_DATE_KHR => VkErrorKind::OutOfDate,
        VK_ERROR_VALIDATION_FAILED_EXT => VkErrorKind::ValidationFailed,
        other => VkErrorKind::Unknown(other),
    }
}

impl VkErrorKind {
    /// Whether the failure indicates a broken device that cannot be reused.
    pub fn is_fatal_device_error(self) -> bool {
        matches!(self, VkErrorKind::DeviceLost | VkErrorKind::InitializationFailed)
    }

    /// Whether the failure is an allocation failure the guest may recover from.
    pub fn is_out_of_memory(self) -> bool {
        matches!(self, VkErrorKind::OutOfHostMemory | VkErrorKind::OutOfDeviceMemory)
    }

    /// Whether the failure is a usage/validation error.
    pub fn is_validation(self) -> bool {
        matches!(self, VkErrorKind::ValidationFailed)
    }
}

pub fn vk_result_name(rc: i32) -> &'static str {
    match rc {
        VK_SUCCESS => "VK_SUCCESS",
        VK_NOT_READY => "VK_NOT_READY",
        VK_TIMEOUT => "VK_TIMEOUT",
        VK_EVENT_SET => "VK_EVENT_SET",
        VK_EVENT_RESET => "VK_EVENT_RESET",
        VK_INCOMPLETE => "VK_INCOMPLETE",
        VK_ERROR_OUT_OF_HOST_MEMORY => "VK_ERROR_OUT_OF_HOST_MEMORY",
        VK_ERROR_OUT_OF_DEVICE_MEMORY => "VK_ERROR_OUT_OF_DEVICE_MEMORY",
        VK_ERROR_INITIALIZATION_FAILED => "VK_ERROR_INITIALIZATION_FAILED",
        VK_ERROR_DEVICE_LOST => "VK_ERROR_DEVICE_LOST",
        VK_ERROR_MEMORY_MAP_FAILED => "VK_ERROR_MEMORY_MAP_FAILED",
        VK_ERROR_LAYER_NOT_PRESENT => "VK_ERROR_LAYER_NOT_PRESENT",
        VK_ERROR_EXTENSION_NOT_PRESENT => "VK_ERROR_EXTENSION_NOT_PRESENT",
        VK_ERROR_FEATURE_NOT_PRESENT => "VK_ERROR_FEATURE_NOT_PRESENT",
        VK_ERROR_INCOMPATIBLE_DRIVER => "VK_ERROR_INCOMPATIBLE_DRIVER",
        VK_ERROR_TOO_MANY_OBJECTS => "VK_ERROR_TOO_MANY_OBJECTS",
        VK_ERROR_FORMAT_NOT_SUPPORTED => "VK_ERROR_FORMAT_NOT_SUPPORTED",
        VK_ERROR_FRAGMENTED_POOL => "VK_ERROR_FRAGMENTED_POOL",
        VK_ERROR_UNKNOWN => "VK_ERROR_UNKNOWN",
        VK_ERROR_OUT_OF_POOL_MEMORY => "VK_ERROR_OUT_OF_POOL_MEMORY",
        VK_ERROR_INVALID_EXTERNAL_HANDLE => "VK_ERROR_INVALID_EXTERNAL_HANDLE",
        VK_ERROR_SURFACE_LOST_KHR => "VK_ERROR_SURFACE_LOST_KHR",
        VK_ERROR_OUT_OF_DATE_KHR => "VK_ERROR_OUT_OF_DATE_KHR",
        VK_ERROR_VALIDATION_FAILED_EXT => "VK_ERROR_VALIDATION_FAILED_EXT",
        _ => "VK_ERROR_UNRECOGNIZED",
    }
}

pub fn vk_result_description(rc: i32) -> &'static str {
    match vk_result_kind(rc) {
        VkErrorKind::Success => "operation completed successfully",
        VkErrorKind::NotReady => "fence or query is not ready yet",
        VkErrorKind::Timeout => "operation timed out before completing",
        VkErrorKind::EventSet => "event was already set",
        VkErrorKind::EventReset => "event was reset",
        VkErrorKind::Incomplete => "output array was too small; result is incomplete",
        VkErrorKind::OutOfHostMemory => "host memory allocation failed",
        VkErrorKind::OutOfDeviceMemory => "device memory allocation failed",
        VkErrorKind::InitializationFailed => "object initialization failed",
        VkErrorKind::DeviceLost => "device is lost and can no longer be used",
        VkErrorKind::MemoryMapFailed => "memory mapping failed",
        VkErrorKind::LayerNotPresent => "requested layer is not available",
        VkErrorKind::ExtensionNotPresent => "requested extension is not available",
        VkErrorKind::FeatureNotPresent => "requested feature is not available",
        VkErrorKind::IncompatibleDriver => "loader or driver is incompatible",
        VkErrorKind::TooManyObjects => "too many objects of this type are alive",
        VkErrorKind::FormatNotSupported => "format is not supported",
        VkErrorKind::FragmentedPool => "pool is fragmented",
        VkErrorKind::OutOfPoolMemory => "descriptor pool is out of memory",
        VkErrorKind::InvalidExternalHandle => "external handle is invalid",
        VkErrorKind::SurfaceLost => "surface was lost",
        VkErrorKind::OutOfDate => "swapchain is out of date",
        VkErrorKind::ValidationFailed => "usage violated a Vulkan validation rule",
        VkErrorKind::Unknown(_) => "unrecognized VkResult code",
    }
}

/// A failed Vulkan operation: the operation name, raw `VkResult` code, and an
/// optional human-readable detail. Converts into `anyhow::Error` via `?`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkFailure {
    pub op: &'static str,
    pub code: i32,
    pub detail: String,
}

impl VkFailure {
    pub fn new(op: &'static str, code: i32, detail: impl Into<String>) -> Self {
        Self { op, code, detail: detail.into() }
    }

    /// Validation failure raised by the software state machine.
    pub fn validation(op: &'static str, detail: impl Into<String>) -> Self {
        Self { op, code: VK_ERROR_VALIDATION_FAILED_EXT, detail: detail.into() }
    }

    pub fn kind(&self) -> VkErrorKind {
        vk_result_kind(self.code)
    }

    pub fn name(&self) -> &'static str {
        vk_result_name(self.code)
    }

    pub fn is_validation(&self) -> bool {
        self.kind().is_validation()
    }

    pub fn is_out_of_memory(&self) -> bool {
        self.kind().is_out_of_memory()
    }

    pub fn is_device_lost(&self) -> bool {
        self.kind() == VkErrorKind::DeviceLost
    }
}

impl std::fmt::Display for VkFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.detail.is_empty() {
            write!(f, "{} failed: {} ({})", self.op, self.name(), self.code)
        } else {
            write!(f, "{} failed: {} ({}): {}", self.op, self.name(), self.code, self.detail)
        }
    }
}

impl std::error::Error for VkFailure {}

pub type VkResult<T> = std::result::Result<T, VkFailure>;

/// Turn a raw `VkResult` into `Ok(())` or a mapped `VkFailure`.
pub fn vk_check(op: &'static str, rc: i32) -> VkResult<()> {
    if rc == VK_SUCCESS {
        Ok(())
    } else {
        Err(VkFailure::new(op, rc, ""))
    }
}

// ---------------------------------------------------------------------------
// Device / queue family / memory info
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryType {
    pub property_flags: u32,
    pub heap_index: u32,
}

impl MemoryType {
    pub fn is_device_local(&self) -> bool {
        self.property_flags & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT != 0
    }
    pub fn is_host_visible(&self) -> bool {
        self.property_flags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT != 0
    }
    pub fn is_host_coherent(&self) -> bool {
        self.property_flags & VK_MEMORY_PROPERTY_HOST_COHERENT_BIT != 0
    }
    pub fn is_host_cached(&self) -> bool {
        self.property_flags & VK_MEMORY_PROPERTY_HOST_CACHED_BIT != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryHeap {
    pub size: u64,
    pub flags: u32,
}

impl MemoryHeap {
    pub fn is_device_local(&self) -> bool {
        self.flags & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT != 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemoryProperties {
    pub memory_types: Vec<MemoryType>,
    pub memory_heaps: Vec<MemoryHeap>,
}

impl MemoryProperties {
    /// First memory type whose index is set in `type_bits` and that has all
    /// `required_flags`.
    pub fn find_memory_type(&self, type_bits: u32, required_flags: u32) -> Option<u32> {
        self.memory_types.iter().enumerate().find_map(|(i, t)| {
            if i < 32
                && type_bits & (1 << i) != 0
                && t.property_flags & required_flags == required_flags
            {
                Some(i as u32)
            } else {
                None
            }
        })
    }

    /// Like [`find_memory_type`] but prefers a type that also carries
    /// `preferred_flags`; falls back to the first matching type.
    pub fn find_memory_type_preferred(
        &self,
        type_bits: u32,
        required_flags: u32,
        preferred_flags: u32,
    ) -> Option<u32> {
        let exact = self.find_memory_type(
            type_bits & self.mask_with_flags(preferred_flags | required_flags),
            required_flags,
        );
        exact.or_else(|| self.find_memory_type(type_bits, required_flags))
    }

    fn mask_with_flags(&self, flags: u32) -> u32 {
        let mut mask = 0u32;
        for (i, t) in self.memory_types.iter().enumerate().take(32) {
            if t.property_flags & flags == flags {
                mask |= 1 << i;
            }
        }
        mask
    }

    /// Total byte capacity of a heap, if it exists.
    pub fn heap_size(&self, heap_index: u32) -> Option<u64> {
        self.memory_heaps.get(heap_index as usize).map(|h| h.size)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueFamilyInfo {
    pub index: u32,
    pub queue_flags: u32,
    pub queue_count: u32,
    pub timestamp_valid_bits: u32,
    pub min_image_transfer_granularity: [u32; 3],
}

impl QueueFamilyInfo {
    pub fn supports_graphics(&self) -> bool {
        self.queue_flags & VK_QUEUE_GRAPHICS_BIT != 0
    }
    pub fn supports_compute(&self) -> bool {
        self.queue_flags & VK_QUEUE_COMPUTE_BIT != 0
    }
    pub fn supports_transfer(&self) -> bool {
        self.queue_flags & VK_QUEUE_TRANSFER_BIT != 0
    }
    pub fn supports_sparse_binding(&self) -> bool {
        self.queue_flags & VK_QUEUE_SPARSE_BINDING_BIT != 0
    }
}

/// Parse `VkQueueFamilyProperties[count]` bytes (24 bytes per entry).
pub fn parse_queue_family_properties(bytes: &[u8]) -> VkResult<Vec<QueueFamilyInfo>> {
    if bytes.len() % VK_QUEUE_FAMILY_PROPERTIES_SIZE != 0 {
        return Err(VkFailure::new(
            "vkGetPhysicalDeviceQueueFamilyProperties",
            VK_ERROR_INITIALIZATION_FAILED,
            format!(
                "buffer length {} is not a multiple of {}",
                bytes.len(),
                VK_QUEUE_FAMILY_PROPERTIES_SIZE
            ),
        ));
    }
    let mut out = Vec::with_capacity(bytes.len() / VK_QUEUE_FAMILY_PROPERTIES_SIZE);
    for (i, chunk) in bytes.chunks_exact(VK_QUEUE_FAMILY_PROPERTIES_SIZE).enumerate() {
        let u = |off: usize| u32::from_le_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        out.push(QueueFamilyInfo {
            index: i as u32,
            queue_flags: u(0),
            queue_count: u(4),
            timestamp_valid_bits: u(8),
            min_image_transfer_granularity: [u(12), u(16), u(20)],
        });
    }
    Ok(out)
}

/// Subset of `VkPhysicalDeviceLimits` the bridge's validation uses.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceLimits {
    pub max_image_dimension_1d: u32,
    pub max_image_dimension_2d: u32,
    pub max_image_dimension_3d: u32,
    pub max_image_dimension_cube: u32,
    pub max_image_array_layers: u32,
    pub max_memory_allocation_count: u32,
    pub max_sampler_allocation_count: u32,
    pub buffer_image_granularity: u64,
    pub sparse_address_space_size: u64,
    pub max_bound_descriptor_sets: u32,
    pub max_per_stage_descriptor_samplers: u32,
    pub max_per_stage_descriptor_uniform_buffers: u32,
    pub max_per_stage_descriptor_storage_buffers: u32,
    pub max_per_stage_descriptor_sampled_images: u32,
    pub max_per_stage_descriptor_storage_images: u32,
    pub max_vertex_input_attributes: u32,
    pub max_vertex_input_bindings: u32,
    pub max_compute_shared_memory_size: u32,
    pub max_compute_work_group_count: [u32; 3],
    pub max_compute_work_group_invocations: u32,
    pub max_compute_work_group_size: [u32; 3],
    pub max_draw_indexed_index_value: u32,
    pub max_sampler_anisotropy: f32,
    pub min_memory_map_alignment: u64,
    pub min_uniform_buffer_offset_alignment: u64,
    pub min_storage_buffer_offset_alignment: u64,
    pub max_framebuffer_width: u32,
    pub max_framebuffer_height: u32,
    pub max_framebuffer_layers: u32,
    pub max_color_attachments: u32,
    pub timestamp_period: f32,
    pub optimal_buffer_copy_offset_alignment: u64,
    pub non_coherent_atom_size: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PhysicalDeviceInfo {
    pub api_version: u32,
    pub driver_version: u32,
    pub vendor_id: u32,
    pub device_id: u32,
    pub device_type: u32,
    pub device_name: String,
    pub pipeline_cache_uuid: [u8; 16],
    pub limits: DeviceLimits,
}

/// Human-readable `VkPhysicalDeviceType` name.
pub fn device_type_name(device_type: u32) -> &'static str {
    match device_type {
        0 => "other",
        1 => "integrated-gpu",
        2 => "discrete-gpu",
        3 => "virtual-gpu",
        4 => "cpu",
        _ => "unknown",
    }
}

pub fn api_version_major(version: u32) -> u32 {
    version >> 22
}

pub fn api_version_minor(version: u32) -> u32 {
    (version >> 12) & 0x3FF
}

pub fn api_version_patch(version: u32) -> u32 {
    version & 0xFFF
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkPhysicalDeviceLimitsRaw {
    max_image_dimension_1d: u32,
    max_image_dimension_2d: u32,
    max_image_dimension_3d: u32,
    max_image_dimension_cube: u32,
    max_image_array_layers: u32,
    max_texel_buffer_elements: u32,
    max_uniform_buffer_range: u32,
    max_storage_buffer_range: u32,
    max_push_constants_size: u32,
    max_memory_allocation_count: u32,
    max_sampler_allocation_count: u32,
    buffer_image_granularity: u64,
    sparse_address_space_size: u64,
    max_bound_descriptor_sets: u32,
    max_per_stage_descriptor_samplers: u32,
    max_per_stage_descriptor_uniform_buffers: u32,
    max_per_stage_descriptor_storage_buffers: u32,
    max_per_stage_descriptor_sampled_images: u32,
    max_per_stage_descriptor_storage_images: u32,
    max_per_stage_descriptor_input_attachments: u32,
    max_per_stage_resources: u32,
    max_descriptor_set_samplers: u32,
    max_descriptor_set_uniform_buffers: u32,
    max_descriptor_set_uniform_buffers_dynamic: u32,
    max_descriptor_set_storage_buffers: u32,
    max_descriptor_set_storage_buffers_dynamic: u32,
    max_descriptor_set_sampled_images: u32,
    max_descriptor_set_storage_images: u32,
    max_descriptor_set_input_attachments: u32,
    max_vertex_input_attributes: u32,
    max_vertex_input_bindings: u32,
    max_vertex_input_attribute_offset: u32,
    max_vertex_input_binding_stride: u32,
    max_vertex_output_components: u32,
    max_tessellation_generation_level: u32,
    max_tessellation_patch_size: u32,
    max_tessellation_control_per_vertex_input_components: u32,
    max_tessellation_control_per_vertex_output_components: u32,
    max_tessellation_control_per_patch_output_components: u32,
    max_tessellation_control_total_output_components: u32,
    max_tessellation_evaluation_input_components: u32,
    max_tessellation_evaluation_output_components: u32,
    max_geometry_shader_invocations: u32,
    max_geometry_input_components: u32,
    max_geometry_output_components: u32,
    max_geometry_output_vertices: u32,
    max_geometry_total_output_components: u32,
    max_fragment_input_components: u32,
    max_fragment_output_attachments: u32,
    max_fragment_dual_src_attachments: u32,
    max_fragment_combined_output_resources: u32,
    max_compute_shared_memory_size: u32,
    max_compute_work_group_count: [u32; 3],
    max_compute_work_group_invocations: u32,
    max_compute_work_group_size: [u32; 3],
    sub_pixel_precision_bits: u32,
    sub_texel_precision_bits: u32,
    mipmap_precision_bits: u32,
    max_draw_indexed_index_value: u32,
    max_draw_indirect_count: u32,
    max_sampler_lod_bias: f32,
    max_sampler_anisotropy: f32,
    max_viewports: u32,
    max_viewport_dimensions: [u32; 2],
    viewport_bounds_range: [f32; 2],
    viewport_sub_pixel_bits: u32,
    min_memory_map_alignment: usize,
    min_texel_buffer_offset_alignment: u64,
    min_uniform_buffer_offset_alignment: u64,
    min_storage_buffer_offset_alignment: u64,
    min_texel_offset: i32,
    max_texel_offset: u32,
    min_texel_gather_offset: i32,
    max_texel_gather_offset: u32,
    min_interpolation_offset: f32,
    max_interpolation_offset: f32,
    sub_pixel_interpolation_offset_bits: u32,
    max_framebuffer_width: u32,
    max_framebuffer_height: u32,
    max_framebuffer_layers: u32,
    framebuffer_color_sample_counts: u32,
    framebuffer_depth_sample_counts: u32,
    framebuffer_stencil_sample_counts: u32,
    framebuffer_no_attachments_sample_counts: u32,
    max_color_attachments: u32,
    sampled_image_color_sample_counts: u32,
    sampled_image_integer_sample_counts: u32,
    sampled_image_depth_sample_counts: u32,
    sampled_image_stencil_sample_counts: u32,
    storage_image_sample_counts: u32,
    max_sample_mask_words: u32,
    timestamp_compute_and_graphics: u32,
    timestamp_period: f32,
    max_clip_distances: u32,
    max_cull_distances: u32,
    max_combined_clip_and_cull_distances: u32,
    discrete_queue_priorities: u32,
    point_size_range: [f32; 2],
    line_width_range: [f32; 2],
    point_size_granularity: f32,
    line_width_granularity: f32,
    strict_lines: u32,
    standard_sample_locations: u32,
    optimal_buffer_copy_offset_alignment: u64,
    optimal_buffer_copy_row_pitch_alignment: u64,
    non_coherent_atom_size: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkPhysicalDeviceSparsePropertiesRaw {
    residency_standard_2d_block_shape: u32,
    residency_standard_2d_multisample_block_shape: u32,
    residency_standard_3d_block_shape: u32,
    residency_aligned_mip_size: u32,
    residency_non_resident_strict: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkPhysicalDevicePropertiesRaw {
    api_version: u32,
    driver_version: u32,
    vendor_id: u32,
    device_id: u32,
    device_type: u32,
    device_name: [u8; 256],
    pipeline_cache_uuid: [u8; 16],
    limits: VkPhysicalDeviceLimitsRaw,
    sparse_properties: VkPhysicalDeviceSparsePropertiesRaw,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct VkMemoryTypeRaw {
    property_flags: u32,
    heap_index: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct VkMemoryHeapRaw {
    size: u64,
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkPhysicalDeviceMemoryPropertiesRaw {
    memory_type_count: u32,
    memory_types: [VkMemoryTypeRaw; 32],
    memory_heap_count: u32,
    memory_heaps: [VkMemoryHeapRaw; 16],
}

const _: () = {
    assert!(std::mem::size_of::<VkPhysicalDeviceLimitsRaw>() == 504);
    assert!(std::mem::size_of::<VkPhysicalDeviceSparsePropertiesRaw>() == 20);
    assert!(std::mem::size_of::<VkPhysicalDevicePropertiesRaw>() == VK_PHYSICAL_DEVICE_PROPERTIES_SIZE);
    assert!(std::mem::offset_of!(VkPhysicalDevicePropertiesRaw, limits) == 296);
    assert!(std::mem::offset_of!(VkPhysicalDevicePropertiesRaw, sparse_properties) == 800);
    assert!(std::mem::size_of::<VkPhysicalDeviceMemoryPropertiesRaw>() == VK_PHYSICAL_DEVICE_MEMORY_PROPERTIES_SIZE);
    assert!(std::mem::offset_of!(VkPhysicalDeviceMemoryPropertiesRaw, memory_heaps) == 264);
};

/// Parse the raw 824-byte `VkPhysicalDeviceProperties` blob returned by the
/// ICD into the bridge's structured subset.
pub fn parse_physical_device_properties(bytes: &[u8]) -> VkResult<PhysicalDeviceInfo> {
    if bytes.len() < VK_PHYSICAL_DEVICE_PROPERTIES_SIZE {
        return Err(VkFailure::new(
            "vkGetPhysicalDeviceProperties",
            VK_ERROR_INITIALIZATION_FAILED,
            format!("properties buffer is {} bytes, expected at least {VK_PHYSICAL_DEVICE_PROPERTIES_SIZE}", bytes.len()),
        ));
    }
    // SAFETY: the raw struct is plain-old-data (no pointers) and the slice is
    // at least as large as the struct; read_unaligned tolerates any alignment.
    let raw = unsafe { ptr::read_unaligned(bytes.as_ptr() as *const VkPhysicalDevicePropertiesRaw) };
    let name_len = raw.device_name.iter().position(|&b| b == 0).unwrap_or(raw.device_name.len());
    let device_name = String::from_utf8_lossy(&raw.device_name[..name_len]).into_owned();
    let l = raw.limits;
    Ok(PhysicalDeviceInfo {
        api_version: raw.api_version,
        driver_version: raw.driver_version,
        vendor_id: raw.vendor_id,
        device_id: raw.device_id,
        device_type: raw.device_type,
        device_name,
        pipeline_cache_uuid: raw.pipeline_cache_uuid,
        limits: DeviceLimits {
            max_image_dimension_1d: l.max_image_dimension_1d,
            max_image_dimension_2d: l.max_image_dimension_2d,
            max_image_dimension_3d: l.max_image_dimension_3d,
            max_image_dimension_cube: l.max_image_dimension_cube,
            max_image_array_layers: l.max_image_array_layers,
            max_memory_allocation_count: l.max_memory_allocation_count,
            max_sampler_allocation_count: l.max_sampler_allocation_count,
            buffer_image_granularity: l.buffer_image_granularity,
            sparse_address_space_size: l.sparse_address_space_size,
            max_bound_descriptor_sets: l.max_bound_descriptor_sets,
            max_per_stage_descriptor_samplers: l.max_per_stage_descriptor_samplers,
            max_per_stage_descriptor_uniform_buffers: l.max_per_stage_descriptor_uniform_buffers,
            max_per_stage_descriptor_storage_buffers: l.max_per_stage_descriptor_storage_buffers,
            max_per_stage_descriptor_sampled_images: l.max_per_stage_descriptor_sampled_images,
            max_per_stage_descriptor_storage_images: l.max_per_stage_descriptor_storage_images,
            max_vertex_input_attributes: l.max_vertex_input_attributes,
            max_vertex_input_bindings: l.max_vertex_input_bindings,
            max_compute_shared_memory_size: l.max_compute_shared_memory_size,
            max_compute_work_group_count: l.max_compute_work_group_count,
            max_compute_work_group_invocations: l.max_compute_work_group_invocations,
            max_compute_work_group_size: l.max_compute_work_group_size,
            max_draw_indexed_index_value: l.max_draw_indexed_index_value,
            max_sampler_anisotropy: l.max_sampler_anisotropy,
            min_memory_map_alignment: l.min_memory_map_alignment as u64,
            min_uniform_buffer_offset_alignment: l.min_uniform_buffer_offset_alignment,
            min_storage_buffer_offset_alignment: l.min_storage_buffer_offset_alignment,
            max_framebuffer_width: l.max_framebuffer_width,
            max_framebuffer_height: l.max_framebuffer_height,
            max_framebuffer_layers: l.max_framebuffer_layers,
            max_color_attachments: l.max_color_attachments,
            timestamp_period: l.timestamp_period,
            optimal_buffer_copy_offset_alignment: l.optimal_buffer_copy_offset_alignment,
            non_coherent_atom_size: l.non_coherent_atom_size,
        },
    })
}

/// Parse the raw 520-byte `VkPhysicalDeviceMemoryProperties` blob.
pub fn parse_memory_properties(bytes: &[u8]) -> VkResult<MemoryProperties> {
    if bytes.len() < VK_PHYSICAL_DEVICE_MEMORY_PROPERTIES_SIZE {
        return Err(VkFailure::new(
            "vkGetPhysicalDeviceMemoryProperties",
            VK_ERROR_INITIALIZATION_FAILED,
            format!("memory properties buffer is {} bytes, expected at least {VK_PHYSICAL_DEVICE_MEMORY_PROPERTIES_SIZE}", bytes.len()),
        ));
    }
    // SAFETY: plain-old-data read of a correctly sized buffer (see above).
    let raw = unsafe { ptr::read_unaligned(bytes.as_ptr() as *const VkPhysicalDeviceMemoryPropertiesRaw) };
    let type_count = (raw.memory_type_count as usize).min(32);
    let heap_count = (raw.memory_heap_count as usize).min(16);
    Ok(MemoryProperties {
        memory_types: raw.memory_types[..type_count]
            .iter()
            .map(|t| MemoryType { property_flags: t.property_flags, heap_index: t.heap_index })
            .collect(),
        memory_heaps: raw.memory_heaps[..heap_count]
            .iter()
            .map(|h| MemoryHeap { size: h.size, flags: h.flags })
            .collect(),
    })
}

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

#[repr(C)]
struct VkExtent3D {
    width: u32,
    height: u32,
    depth: u32,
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
struct VkImageViewCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    image: *mut c_void,
    view_type: u32,
    format: u32,
    components: [u32; 4],
    subresource_range: VkImageSubresourceRangeRaw,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct VkMemoryRequirementsRaw {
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
struct VkMappedMemoryRange {
    s_type: u32,
    p_next: *const c_void,
    memory: *mut c_void,
    offset: u64,
    size: u64,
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
struct VkMemoryBarrierRaw {
    s_type: u32,
    p_next: *const c_void,
    src_access_mask: u32,
    dst_access_mask: u32,
}

#[repr(C)]
struct VkBufferMemoryBarrierRaw {
    s_type: u32,
    p_next: *const c_void,
    src_access_mask: u32,
    dst_access_mask: u32,
    src_queue_family_index: u32,
    dst_queue_family_index: u32,
    buffer: *mut c_void,
    offset: u64,
    size: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkImageSubresourceRangeRaw {
    aspect_mask: u32,
    base_mip_level: u32,
    level_count: u32,
    base_array_layer: u32,
    layer_count: u32,
}

#[repr(C)]
struct VkImageMemoryBarrierRaw {
    s_type: u32,
    p_next: *const c_void,
    src_access_mask: u32,
    dst_access_mask: u32,
    old_layout: u32,
    new_layout: u32,
    src_queue_family_index: u32,
    dst_queue_family_index: u32,
    image: *mut c_void,
    subresource_range: VkImageSubresourceRangeRaw,
}

#[repr(C)]
struct VkDescriptorSetLayoutBindingRaw {
    binding: u32,
    descriptor_type: u32,
    descriptor_count: u32,
    stage_flags: u32,
    p_immutable_samplers: *const *mut c_void,
}

#[repr(C)]
struct VkDescriptorSetLayoutCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    binding_count: u32,
    p_bindings: *const VkDescriptorSetLayoutBindingRaw,
}

#[repr(C)]
struct VkDescriptorPoolSizeRaw {
    ty: u32,
    descriptor_count: u32,
}

#[repr(C)]
struct VkDescriptorPoolCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    max_sets: u32,
    pool_size_count: u32,
    p_pool_sizes: *const VkDescriptorPoolSizeRaw,
}

#[repr(C)]
struct VkDescriptorSetAllocateInfo {
    s_type: u32,
    p_next: *const c_void,
    descriptor_pool: *mut c_void,
    descriptor_set_count: u32,
    p_set_layouts: *const *mut c_void,
}

#[repr(C)]
struct VkDescriptorBufferInfoRaw {
    buffer: *mut c_void,
    offset: u64,
    range: u64,
}

#[repr(C)]
struct VkDescriptorImageInfoRaw {
    sampler: *mut c_void,
    image_view: *mut c_void,
    image_layout: u32,
}

#[repr(C)]
struct VkWriteDescriptorSetRaw {
    s_type: u32,
    p_next: *const c_void,
    dst_set: *mut c_void,
    dst_binding: u32,
    dst_array_element: u32,
    descriptor_count: u32,
    descriptor_type: u32,
    p_image_info: *const VkDescriptorImageInfoRaw,
    p_buffer_info: *const VkDescriptorBufferInfoRaw,
    p_texel_buffer_view: *const *mut c_void,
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
struct VkFenceCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
}

#[repr(C)]
struct VkSemaphoreCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
}

#[repr(C)]
struct VkSubmitInfoRaw {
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

type VkGetPhysicalDeviceMemoryPropertiesFn = unsafe extern "C" fn(*mut c_void, *mut u8);
type VkCreateBufferFn =
    unsafe extern "C" fn(*mut c_void, *const VkBufferCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyBufferFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkGetBufferMemoryRequirementsFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut VkMemoryRequirementsRaw);
type VkCreateImageFn =
    unsafe extern "C" fn(*mut c_void, *const VkImageCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyImageFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkGetImageMemoryRequirementsFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut VkMemoryRequirementsRaw);
type VkCreateImageViewFn =
    unsafe extern "C" fn(*mut c_void, *const VkImageViewCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyImageViewFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkAllocateMemoryFn =
    unsafe extern "C" fn(*mut c_void, *const VkMemoryAllocateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkFreeMemoryFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkMapMemoryFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u64, u64, u32, *mut *mut c_void) -> i32;
type VkUnmapMemoryFn = unsafe extern "C" fn(*mut c_void, *mut c_void);
type VkFlushMappedMemoryRangesFn = unsafe extern "C" fn(*mut c_void, u32, *const VkMappedMemoryRange) -> i32;
type VkInvalidateMappedMemoryRangesFn =
    unsafe extern "C" fn(*mut c_void, u32, *const VkMappedMemoryRange) -> i32;
type VkBindBufferMemoryFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, u64) -> i32;
type VkBindImageMemoryFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, u64) -> i32;
type VkCreateCommandPoolFn =
    unsafe extern "C" fn(*mut c_void, *const VkCommandPoolCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyCommandPoolFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkAllocateCommandBuffersFn =
    unsafe extern "C" fn(*mut c_void, *const VkCommandBufferAllocateInfo, *mut *mut c_void) -> i32;
type VkFreeCommandBuffersFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u32, *const *mut c_void);
type VkResetCommandPoolFn = unsafe extern "C" fn(*mut c_void, *mut c_void, u32) -> i32;
type VkResetCommandBufferFn = unsafe extern "C" fn(*mut c_void, u32) -> i32;
type VkBeginCommandBufferFn = unsafe extern "C" fn(*mut c_void, *const VkCommandBufferBeginInfo) -> i32;
type VkEndCommandBufferFn = unsafe extern "C" fn(*mut c_void) -> i32;
type VkCmdPipelineBarrierFn = unsafe extern "C" fn(
    *mut c_void,
    u32,
    u32,
    u32,
    u32,
    *const VkMemoryBarrierRaw,
    u32,
    *const VkBufferMemoryBarrierRaw,
    u32,
    *const VkImageMemoryBarrierRaw,
);
type VkCreateDescriptorSetLayoutFn = unsafe extern "C" fn(
    *mut c_void,
    *const VkDescriptorSetLayoutCreateInfo,
    *const c_void,
    *mut *mut c_void,
) -> i32;
type VkDestroyDescriptorSetLayoutFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkCreateDescriptorPoolFn =
    unsafe extern "C" fn(*mut c_void, *const VkDescriptorPoolCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyDescriptorPoolFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkAllocateDescriptorSetsFn =
    unsafe extern "C" fn(*mut c_void, *const VkDescriptorSetAllocateInfo, *mut *mut c_void) -> i32;
type VkFreeDescriptorSetsFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u32, *const *mut c_void) -> i32;
type VkResetDescriptorPoolFn = unsafe extern "C" fn(*mut c_void, *mut c_void, u32) -> i32;
type VkUpdateDescriptorSetsFn = unsafe extern "C" fn(
    *mut c_void,
    u32,
    *const VkWriteDescriptorSetRaw,
    u32,
    *const c_void,
);
type VkCreateSamplerFn =
    unsafe extern "C" fn(*mut c_void, *const VkSamplerCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroySamplerFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkCreateFenceFn =
    unsafe extern "C" fn(*mut c_void, *const VkFenceCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroyFenceFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkResetFencesFn = unsafe extern "C" fn(*mut c_void, u32, *const *mut c_void) -> i32;
type VkWaitForFencesFn =
    unsafe extern "C" fn(*mut c_void, u32, *const *mut c_void, u32, u64) -> i32;
type VkGetFenceStatusFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32;
type VkCreateSemaphoreFn =
    unsafe extern "C" fn(*mut c_void, *const VkSemaphoreCreateInfo, *const c_void, *mut *mut c_void) -> i32;
type VkDestroySemaphoreFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void);
type VkQueueSubmitFn =
    unsafe extern "C" fn(*mut c_void, u32, *const VkSubmitInfoRaw, *mut c_void) -> i32;
type VkQueueWaitIdleFn = unsafe extern "C" fn(*mut c_void) -> i32;
type VkDeviceWaitIdleFn = unsafe extern "C" fn(*mut c_void) -> i32;

// ---------------------------------------------------------------------------
// Shared descriptions used by both the hardware bridge and the software model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryRequirements {
    pub size: u64,
    pub alignment: u64,
    pub memory_type_bits: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandBufferState {
    Initial,
    Recording,
    Executable,
    Pending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DescriptorBinding {
    pub binding: u32,
    pub descriptor_type: u32,
    pub descriptor_count: u32,
    pub stage_flags: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DescriptorWrite {
    pub set: u64,
    pub binding: u32,
    pub array_element: u32,
    pub buffer: Option<u64>,
    pub offset: u64,
    pub range: u64,
    pub sampler: Option<u64>,
    pub image: Option<u64>,
    pub image_layout: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MappedRange {
    pub memory: u64,
    pub offset: u64,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageDesc {
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub usage: u32,
    pub tiling: u32,
    pub initial_layout: u32,
}

impl ImageDesc {
    pub fn rgba8(width: u32, height: u32, usage: u32) -> Self {
        Self {
            width,
            height,
            format: VK_FORMAT_R8G8B8A8_UNORM,
            usage,
            tiling: VK_IMAGE_TILING_OPTIMAL,
            initial_layout: VK_IMAGE_LAYOUT_UNDEFINED,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubmitInfo {
    pub wait_semaphores: Vec<u64>,
    pub wait_stage_masks: Vec<u32>,
    pub command_buffers: Vec<u64>,
    pub signal_semaphores: Vec<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryBarrier {
    pub src_access_mask: u32,
    pub dst_access_mask: u32,
}

impl MemoryBarrier {
    pub fn new(src_access_mask: u32, dst_access_mask: u32) -> Self {
        Self { src_access_mask, dst_access_mask }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferBarrier {
    pub buffer: u64,
    pub offset: u64,
    pub size: u64,
    pub src_access_mask: u32,
    pub dst_access_mask: u32,
    pub src_queue_family: u32,
    pub dst_queue_family: u32,
}

impl BufferBarrier {
    pub fn whole(buffer: u64, src_access_mask: u32, dst_access_mask: u32) -> Self {
        Self {
            buffer,
            offset: 0,
            size: VK_WHOLE_SIZE,
            src_access_mask,
            dst_access_mask,
            src_queue_family: VK_QUEUE_FAMILY_IGNORED,
            dst_queue_family: VK_QUEUE_FAMILY_IGNORED,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageBarrier {
    pub image: u64,
    pub old_layout: u32,
    pub new_layout: u32,
    pub src_access_mask: u32,
    pub dst_access_mask: u32,
    pub aspect_mask: u32,
    pub base_mip_level: u32,
    pub level_count: u32,
    pub base_array_layer: u32,
    pub layer_count: u32,
    pub src_queue_family: u32,
    pub dst_queue_family: u32,
}

impl ImageBarrier {
    pub fn whole(image: u64, old_layout: u32, new_layout: u32, src_access_mask: u32, dst_access_mask: u32) -> Self {
        Self {
            image,
            old_layout,
            new_layout,
            src_access_mask,
            dst_access_mask,
            aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
            src_queue_family: VK_QUEUE_FAMILY_IGNORED,
            dst_queue_family: VK_QUEUE_FAMILY_IGNORED,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SamplerDesc {
    pub mag_filter: u32,
    pub min_filter: u32,
    pub mipmap_mode: u32,
    pub address_mode_u: u32,
    pub address_mode_v: u32,
    pub address_mode_w: u32,
    pub mip_lod_bias: f32,
    pub anisotropy_enable: bool,
    pub max_anisotropy: f32,
    pub compare_enable: bool,
    pub compare_op: u32,
    pub min_lod: f32,
    pub max_lod: f32,
    pub border_color: u32,
    pub unnormalized_coordinates: bool,
}

impl Default for SamplerDesc {
    fn default() -> Self {
        Self {
            mag_filter: VK_FILTER_LINEAR,
            min_filter: VK_FILTER_LINEAR,
            mipmap_mode: VK_SAMPLER_MIPMAP_MODE_LINEAR,
            address_mode_u: VK_SAMPLER_ADDRESS_MODE_REPEAT,
            address_mode_v: VK_SAMPLER_ADDRESS_MODE_REPEAT,
            address_mode_w: VK_SAMPLER_ADDRESS_MODE_REPEAT,
            mip_lod_bias: 0.0,
            anisotropy_enable: false,
            max_anisotropy: 1.0,
            compare_enable: false,
            compare_op: VK_COMPARE_OP_ALWAYS,
            min_lod: 0.0,
            max_lod: 32.0,
            border_color: VK_BORDER_COLOR_FLOAT_TRANSPARENT_BLACK,
            unnormalized_coordinates: false,
        }
    }
}

fn is_valid_address_mode(mode: u32) -> bool {
    mode <= VK_SAMPLER_ADDRESS_MODE_MIRROR_CLAMP_TO_EDGE
}

fn is_valid_layout(layout: u32) -> bool {
    matches!(
        layout,
        VK_IMAGE_LAYOUT_UNDEFINED
            | VK_IMAGE_LAYOUT_GENERAL
            | VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL
            | VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL
            | VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL
            | VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL
            | VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL
            | VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL
            | VK_IMAGE_LAYOUT_PREINITIALIZED
            | VK_IMAGE_LAYOUT_PRESENT_SRC_KHR
    )
}

/// Validate a sampler description against the device's max anisotropy limit.
pub fn validate_sampler(desc: &SamplerDesc, max_anisotropy: f32) -> std::result::Result<(), &'static str> {
    if desc.mag_filter > VK_FILTER_LINEAR || desc.min_filter > VK_FILTER_LINEAR {
        return Err("magFilter/minFilter must be VK_FILTER_NEAREST or VK_FILTER_LINEAR");
    }
    if desc.mipmap_mode > VK_SAMPLER_MIPMAP_MODE_LINEAR {
        return Err("mipmapMode must be VK_SAMPLER_MIPMAP_MODE_NEAREST or LINEAR");
    }
    if !is_valid_address_mode(desc.address_mode_u)
        || !is_valid_address_mode(desc.address_mode_v)
        || !is_valid_address_mode(desc.address_mode_w)
    {
        return Err("addressMode must be a valid VkSamplerAddressMode");
    }
    if !desc.mip_lod_bias.is_finite() {
        return Err("mipLodBias must be finite");
    }
    if desc.anisotropy_enable && !(desc.max_anisotropy >= 1.0 && desc.max_anisotropy <= max_anisotropy) {
        return Err("maxAnisotropy must be within [1.0, device maxSamplerAnisotropy]");
    }
    if desc.compare_enable && desc.compare_op > VK_COMPARE_OP_ALWAYS {
        return Err("compareOp must be a valid VkCompareOp");
    }
    if !desc.min_lod.is_finite() || !desc.max_lod.is_finite() {
        return Err("minLod/maxLod must be finite");
    }
    if desc.min_lod < 0.0 || desc.max_lod <= 0.0 || desc.min_lod > desc.max_lod {
        return Err("lod range must satisfy 0 <= minLod <= maxLod and maxLod > 0");
    }
    if desc.border_color > VK_BORDER_COLOR_MAX {
        return Err("borderColor must be a valid VkBorderColor");
    }
    if desc.unnormalized_coordinates {
        if desc.min_filter != VK_FILTER_NEAREST
            || desc.mag_filter != VK_FILTER_NEAREST
            || desc.mipmap_mode != VK_SAMPLER_MIPMAP_MODE_NEAREST
            || desc.anisotropy_enable
            || !matches!(
                desc.address_mode_u,
                VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE | VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER
            )
            || !matches!(
                desc.address_mode_v,
                VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE | VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER
            )
            || !matches!(
                desc.address_mode_w,
                VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE | VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER
            )
        {
            return Err("unnormalizedCoordinates requires NEAREST filters, no anisotropy and CLAMP address modes");
        }
    }
    Ok(())
}

/// Validate a descriptor set layout's binding list.
pub fn validate_descriptor_bindings(bindings: &[DescriptorBinding]) -> std::result::Result<(), &'static str> {
    let mut seen = HashSet::new();
    for b in bindings {
        if !seen.insert(b.binding) {
            return Err("descriptor binding numbers must be unique within a set layout");
        }
        if b.descriptor_type > VK_DESCRIPTOR_TYPE_MAX {
            return Err("descriptorType is not a valid VkDescriptorType");
        }
        if b.descriptor_count == 0 {
            return Err("descriptorCount must be greater than zero");
        }
        if b.descriptor_type == VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT && b.descriptor_count != 1 {
            return Err("input attachment bindings must have descriptorCount == 1");
        }
        if b.stage_flags == 0 || b.stage_flags & !VK_SHADER_STAGE_FLAG_BITS_ALL != 0 {
            return Err("stageFlags must contain only valid shader stage bits and be non-zero");
        }
    }
    Ok(())
}

unsafe fn load_sym<T: Copy>(lib: &Library, name: &[u8]) -> Result<T> {
    let sym = lib
        .get::<T>(name)
        .with_context(|| format!("missing Vulkan symbol {}", String::from_utf8_lossy(name)))?;
    Ok(*sym)
}

struct RawBuffer {
    dev: u64,
    raw: *mut c_void,
    size: u64,
    requirements: MemoryRequirements,
    memory: Option<(u64, u64)>,
}

struct RawImage {
    dev: u64,
    raw: *mut c_void,
    desc: ImageDesc,
    requirements: MemoryRequirements,
    memory: Option<(u64, u64)>,
}

struct MappedAlloc {
    offset: u64,
    size: u64,
    ptr: *mut c_void,
}

struct RawMemory {
    dev: u64,
    raw: *mut c_void,
    size: u64,
    type_index: u32,
    property_flags: u32,
    mapped: Option<MappedAlloc>,
}

#[allow(dead_code)]
struct RawImageView {
    dev: u64,
    image: u64,
    raw: *mut c_void,
    format: u32,
}

struct RawCommandPool {
    dev: u64,
    raw: *mut c_void,
    family: u32,
    flags: u32,
}

#[allow(dead_code)]
struct RawCommandBuffer {
    dev: u64,
    pool: u64,
    raw: *mut c_void,
    level: u32,
    state: CommandBufferState,
    usage: u32,
    pending_queue: Option<u64>,
}

struct RawDescriptorLayout {
    dev: u64,
    raw: *mut c_void,
    bindings: Vec<DescriptorBinding>,
}

struct RawDescriptorPool {
    dev: u64,
    raw: *mut c_void,
    flags: u32,
    max_sets: u32,
    live_sets: Vec<u64>,
}

struct RawDescriptorSet {
    dev: u64,
    pool: u64,
    layout: u64,
    raw: *mut c_void,
    bindings: Vec<DescriptorBinding>,
}

struct RawSampler {
    dev: u64,
    raw: *mut c_void,
}

struct RawFence {
    dev: u64,
    raw: *mut c_void,
    signaled: bool,
}

struct RawSemaphore {
    dev: u64,
    raw: *mut c_void,
    signaled: bool,
}

macro_rules! vk_sym {
    ($lib:expr, $name:literal) => {
        load_sym(&$lib, concat!($name, "\0").as_bytes())?
    };
    ($lib:expr, optional $name:literal) => {
        load_sym(&$lib, concat!($name, "\0").as_bytes()).ok()
    };
}

pub struct VulkanHostBridge {
    vk_enum_version: Option<VkEnumerateInstanceVersionFn>,
    vk_create_instance: VkCreateInstanceFn,
    vk_destroy_instance: VkDestroyInstanceFn,
    vk_enum_phys_devs: VkEnumeratePhysicalDevicesFn,
    vk_get_phys_props: VkGetPhysicalDevicePropertiesFn,
    vk_get_queue_family_props: VkGetPhysicalDeviceQueueFamilyPropertiesFn,
    vk_get_memory_props: VkGetPhysicalDeviceMemoryPropertiesFn,
    vk_create_device: VkCreateDeviceFn,
    vk_destroy_device: VkDestroyDeviceFn,
    vk_get_device_queue: VkGetDeviceQueueFn,
    vk_create_shader_module: VkCreateShaderModuleFn,
    vk_destroy_shader_module: VkDestroyShaderModuleFn,
    vk_create_buffer: VkCreateBufferFn,
    vk_destroy_buffer: VkDestroyBufferFn,
    vk_get_buffer_mem_reqs: VkGetBufferMemoryRequirementsFn,
    vk_create_image: VkCreateImageFn,
    vk_destroy_image: VkDestroyImageFn,
    vk_get_image_mem_reqs: VkGetImageMemoryRequirementsFn,
    vk_create_image_view: VkCreateImageViewFn,
    vk_destroy_image_view: VkDestroyImageViewFn,
    vk_allocate_memory: VkAllocateMemoryFn,
    vk_free_memory: VkFreeMemoryFn,
    vk_map_memory: VkMapMemoryFn,
    vk_unmap_memory: VkUnmapMemoryFn,
    vk_flush_mapped_ranges: VkFlushMappedMemoryRangesFn,
    vk_invalidate_mapped_ranges: VkInvalidateMappedMemoryRangesFn,
    vk_bind_buffer_memory: VkBindBufferMemoryFn,
    vk_bind_image_memory: VkBindImageMemoryFn,
    vk_create_command_pool: VkCreateCommandPoolFn,
    vk_destroy_command_pool: VkDestroyCommandPoolFn,
    vk_allocate_command_buffers: VkAllocateCommandBuffersFn,
    vk_free_command_buffers: VkFreeCommandBuffersFn,
    vk_reset_command_pool: VkResetCommandPoolFn,
    vk_reset_command_buffer: VkResetCommandBufferFn,
    vk_begin_command_buffer: VkBeginCommandBufferFn,
    vk_end_command_buffer: VkEndCommandBufferFn,
    vk_cmd_pipeline_barrier: VkCmdPipelineBarrierFn,
    vk_create_descriptor_set_layout: VkCreateDescriptorSetLayoutFn,
    vk_destroy_descriptor_set_layout: VkDestroyDescriptorSetLayoutFn,
    vk_create_descriptor_pool: VkCreateDescriptorPoolFn,
    vk_destroy_descriptor_pool: VkDestroyDescriptorPoolFn,
    vk_allocate_descriptor_sets: VkAllocateDescriptorSetsFn,
    vk_free_descriptor_sets: VkFreeDescriptorSetsFn,
    vk_reset_descriptor_pool: VkResetDescriptorPoolFn,
    vk_update_descriptor_sets: VkUpdateDescriptorSetsFn,
    vk_create_sampler: VkCreateSamplerFn,
    vk_destroy_sampler: VkDestroySamplerFn,
    vk_create_fence: VkCreateFenceFn,
    vk_destroy_fence: VkDestroyFenceFn,
    vk_reset_fences: VkResetFencesFn,
    vk_wait_for_fences: VkWaitForFencesFn,
    vk_get_fence_status: VkGetFenceStatusFn,
    vk_create_semaphore: VkCreateSemaphoreFn,
    vk_destroy_semaphore: VkDestroySemaphoreFn,
    vk_queue_submit: VkQueueSubmitFn,
    vk_queue_wait_idle: VkQueueWaitIdleFn,
    vk_device_wait_idle: VkDeviceWaitIdleFn,

    instances: HashMap<u64, *mut c_void>,
    phys_devs: HashMap<u64, *mut c_void>,
    devices: HashMap<u64, *mut c_void>,
    queues: HashMap<u64, *mut c_void>,
    shader_modules: HashMap<u64, (u64, *mut c_void)>,
    device_memory_props: HashMap<u64, MemoryProperties>,
    device_limits: HashMap<u64, DeviceLimits>,
    buffers: HashMap<u64, RawBuffer>,
    images: HashMap<u64, RawImage>,
    image_views: HashMap<u64, RawImageView>,
    memories: HashMap<u64, RawMemory>,
    command_pools: HashMap<u64, RawCommandPool>,
    command_buffers: HashMap<u64, RawCommandBuffer>,
    descriptor_layouts: HashMap<u64, RawDescriptorLayout>,
    descriptor_pools: HashMap<u64, RawDescriptorPool>,
    descriptor_sets: HashMap<u64, RawDescriptorSet>,
    samplers: HashMap<u64, RawSampler>,
    fences: HashMap<u64, RawFence>,
    semaphores: HashMap<u64, RawSemaphore>,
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
            Ok(Self {
                vk_enum_version: vk_sym!(lib, optional "vkEnumerateInstanceVersion"),
                vk_create_instance: vk_sym!(lib, "vkCreateInstance"),
                vk_destroy_instance: vk_sym!(lib, "vkDestroyInstance"),
                vk_enum_phys_devs: vk_sym!(lib, "vkEnumeratePhysicalDevices"),
                vk_get_phys_props: vk_sym!(lib, "vkGetPhysicalDeviceProperties"),
                vk_get_queue_family_props: vk_sym!(lib, "vkGetPhysicalDeviceQueueFamilyProperties"),
                vk_get_memory_props: vk_sym!(lib, "vkGetPhysicalDeviceMemoryProperties"),
                vk_create_device: vk_sym!(lib, "vkCreateDevice"),
                vk_destroy_device: vk_sym!(lib, "vkDestroyDevice"),
                vk_get_device_queue: vk_sym!(lib, "vkGetDeviceQueue"),
                vk_create_shader_module: vk_sym!(lib, "vkCreateShaderModule"),
                vk_destroy_shader_module: vk_sym!(lib, "vkDestroyShaderModule"),
                vk_create_buffer: vk_sym!(lib, "vkCreateBuffer"),
                vk_destroy_buffer: vk_sym!(lib, "vkDestroyBuffer"),
                vk_get_buffer_mem_reqs: vk_sym!(lib, "vkGetBufferMemoryRequirements"),
                vk_create_image: vk_sym!(lib, "vkCreateImage"),
                vk_destroy_image: vk_sym!(lib, "vkDestroyImage"),
                vk_get_image_mem_reqs: vk_sym!(lib, "vkGetImageMemoryRequirements"),
                vk_create_image_view: vk_sym!(lib, "vkCreateImageView"),
                vk_destroy_image_view: vk_sym!(lib, "vkDestroyImageView"),
                vk_allocate_memory: vk_sym!(lib, "vkAllocateMemory"),
                vk_free_memory: vk_sym!(lib, "vkFreeMemory"),
                vk_map_memory: vk_sym!(lib, "vkMapMemory"),
                vk_unmap_memory: vk_sym!(lib, "vkUnmapMemory"),
                vk_flush_mapped_ranges: vk_sym!(lib, "vkFlushMappedMemoryRanges"),
                vk_invalidate_mapped_ranges: vk_sym!(lib, "vkInvalidateMappedMemoryRanges"),
                vk_bind_buffer_memory: vk_sym!(lib, "vkBindBufferMemory"),
                vk_bind_image_memory: vk_sym!(lib, "vkBindImageMemory"),
                vk_create_command_pool: vk_sym!(lib, "vkCreateCommandPool"),
                vk_destroy_command_pool: vk_sym!(lib, "vkDestroyCommandPool"),
                vk_allocate_command_buffers: vk_sym!(lib, "vkAllocateCommandBuffers"),
                vk_free_command_buffers: vk_sym!(lib, "vkFreeCommandBuffers"),
                vk_reset_command_pool: vk_sym!(lib, "vkResetCommandPool"),
                vk_reset_command_buffer: vk_sym!(lib, "vkResetCommandBuffer"),
                vk_begin_command_buffer: vk_sym!(lib, "vkBeginCommandBuffer"),
                vk_end_command_buffer: vk_sym!(lib, "vkEndCommandBuffer"),
                vk_cmd_pipeline_barrier: vk_sym!(lib, "vkCmdPipelineBarrier"),
                vk_create_descriptor_set_layout: vk_sym!(lib, "vkCreateDescriptorSetLayout"),
                vk_destroy_descriptor_set_layout: vk_sym!(lib, "vkDestroyDescriptorSetLayout"),
                vk_create_descriptor_pool: vk_sym!(lib, "vkCreateDescriptorPool"),
                vk_destroy_descriptor_pool: vk_sym!(lib, "vkDestroyDescriptorPool"),
                vk_allocate_descriptor_sets: vk_sym!(lib, "vkAllocateDescriptorSets"),
                vk_free_descriptor_sets: vk_sym!(lib, "vkFreeDescriptorSets"),
                vk_reset_descriptor_pool: vk_sym!(lib, "vkResetDescriptorPool"),
                vk_update_descriptor_sets: vk_sym!(lib, "vkUpdateDescriptorSets"),
                vk_create_sampler: vk_sym!(lib, "vkCreateSampler"),
                vk_destroy_sampler: vk_sym!(lib, "vkDestroySampler"),
                vk_create_fence: vk_sym!(lib, "vkCreateFence"),
                vk_destroy_fence: vk_sym!(lib, "vkDestroyFence"),
                vk_reset_fences: vk_sym!(lib, "vkResetFences"),
                vk_wait_for_fences: vk_sym!(lib, "vkWaitForFences"),
                vk_get_fence_status: vk_sym!(lib, "vkGetFenceStatus"),
                vk_create_semaphore: vk_sym!(lib, "vkCreateSemaphore"),
                vk_destroy_semaphore: vk_sym!(lib, "vkDestroySemaphore"),
                vk_queue_submit: vk_sym!(lib, "vkQueueSubmit"),
                vk_queue_wait_idle: vk_sym!(lib, "vkQueueWaitIdle"),
                vk_device_wait_idle: vk_sym!(lib, "vkDeviceWaitIdle"),
                instances: HashMap::new(),
                phys_devs: HashMap::new(),
                devices: HashMap::new(),
                queues: HashMap::new(),
                shader_modules: HashMap::new(),
                device_memory_props: HashMap::new(),
                device_limits: HashMap::new(),
                buffers: HashMap::new(),
                images: HashMap::new(),
                image_views: HashMap::new(),
                memories: HashMap::new(),
                command_pools: HashMap::new(),
                command_buffers: HashMap::new(),
                descriptor_layouts: HashMap::new(),
                descriptor_pools: HashMap::new(),
                descriptor_sets: HashMap::new(),
                samplers: HashMap::new(),
                fences: HashMap::new(),
                semaphores: HashMap::new(),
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
        vk_check("vkCreateInstance", rc)?;
        if raw_inst.is_null() {
            bail!("vkCreateInstance returned a null VkInstance");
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
        vk_check("vkEnumeratePhysicalDevices", rc)?;
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut raws = vec![ptr::null_mut(); count as usize];
        let rc = unsafe { (self.vk_enum_phys_devs)(raw_inst, &mut count, raws.as_mut_ptr()) };
        vk_check("vkEnumeratePhysicalDevices", rc)?;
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
        vk_check("vkCreateDevice", rc)?;
        if raw_dev.is_null() {
            bail!("vkCreateDevice returned a null VkDevice");
        }
        let mut raw_props = vec![0u8; VK_PHYSICAL_DEVICE_MEMORY_PROPERTIES_SIZE];
        unsafe { (self.vk_get_memory_props)(raw_phys, raw_props.as_mut_ptr()) };
        let memory_props = parse_memory_properties(&raw_props).unwrap_or_default();
        let mut raw_dev_props = vec![0u8; VK_PHYSICAL_DEVICE_PROPERTIES_SIZE];
        unsafe { (self.vk_get_phys_props)(raw_phys, raw_dev_props.as_mut_ptr()) };
        let limits = parse_physical_device_properties(&raw_dev_props)
            .map(|i| i.limits)
            .unwrap_or_else(|_| software_device_limits());
        let h = self.next_handle;
        self.next_handle += 1;
        self.devices.insert(h, raw_dev);
        self.device_memory_props.insert(h, memory_props);
        self.device_limits.insert(h, limits);
        Ok(h)
    }

    pub fn destroy_device(&mut self, dev_handle: u64) {
        let Some(raw_dev) = self.devices.remove(&dev_handle) else {
            return;
        };
        self.release_device_resources(dev_handle, raw_dev);
        self.device_memory_props.remove(&dev_handle);
        self.device_limits.remove(&dev_handle);
        unsafe { (self.vk_destroy_device)(raw_dev, ptr::null()) };
    }

    fn release_device_resources(&mut self, dev_handle: u64, raw_dev: *mut c_void) {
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
        let pools: Vec<u64> = self
            .command_pools
            .iter()
            .filter(|(_, p)| p.dev == dev_handle)
            .map(|(&h, _)| h)
            .collect();
        for ph in pools {
            if let Some(p) = self.command_pools.remove(&ph) {
                self.command_buffers.retain(|_, cb| cb.pool != ph);
                unsafe { (self.vk_destroy_command_pool)(raw_dev, p.raw, ptr::null()) };
            }
        }
        self.command_buffers.retain(|_, cb| cb.dev != dev_handle);
        let dpools: Vec<u64> = self
            .descriptor_pools
            .iter()
            .filter(|(_, p)| p.dev == dev_handle)
            .map(|(&h, _)| h)
            .collect();
        for dh in dpools {
            if let Some(p) = self.descriptor_pools.remove(&dh) {
                self.descriptor_sets.retain(|_, s| s.pool != dh);
                unsafe { (self.vk_destroy_descriptor_pool)(raw_dev, p.raw, ptr::null()) };
            }
        }
        self.descriptor_sets.retain(|_, s| s.dev != dev_handle);
        let layouts: Vec<u64> = self
            .descriptor_layouts
            .iter()
            .filter(|(_, l)| l.dev == dev_handle)
            .map(|(&h, _)| h)
            .collect();
        for lh in layouts {
            if let Some(l) = self.descriptor_layouts.remove(&lh) {
                unsafe { (self.vk_destroy_descriptor_set_layout)(raw_dev, l.raw, ptr::null()) };
            }
        }
        let samplers: Vec<u64> = self
            .samplers
            .iter()
            .filter(|(_, s)| s.dev == dev_handle)
            .map(|(&h, _)| h)
            .collect();
        for sh in samplers {
            if let Some(s) = self.samplers.remove(&sh) {
                unsafe { (self.vk_destroy_sampler)(raw_dev, s.raw, ptr::null()) };
            }
        }
        let fences: Vec<u64> = self
            .fences
            .iter()
            .filter(|(_, f)| f.dev == dev_handle)
            .map(|(&h, _)| h)
            .collect();
        for fh in fences {
            if let Some(f) = self.fences.remove(&fh) {
                unsafe { (self.vk_destroy_fence)(raw_dev, f.raw, ptr::null()) };
            }
        }
        let sems: Vec<u64> = self
            .semaphores
            .iter()
            .filter(|(_, s)| s.dev == dev_handle)
            .map(|(&h, _)| h)
            .collect();
        for sh in sems {
            if let Some(s) = self.semaphores.remove(&sh) {
                unsafe { (self.vk_destroy_semaphore)(raw_dev, s.raw, ptr::null()) };
            }
        }
        let views: Vec<u64> = self
            .image_views
            .iter()
            .filter(|(_, v)| v.dev == dev_handle)
            .map(|(&h, _)| h)
            .collect();
        for vh in views {
            if let Some(v) = self.image_views.remove(&vh) {
                unsafe { (self.vk_destroy_image_view)(raw_dev, v.raw, ptr::null()) };
            }
        }
        let images: Vec<u64> = self
            .images
            .iter()
            .filter(|(_, i)| i.dev == dev_handle)
            .map(|(&h, _)| h)
            .collect();
        for ih in images {
            if let Some(i) = self.images.remove(&ih) {
                unsafe { (self.vk_destroy_image)(raw_dev, i.raw, ptr::null()) };
            }
        }
        let buffers: Vec<u64> = self
            .buffers
            .iter()
            .filter(|(_, b)| b.dev == dev_handle)
            .map(|(&h, _)| h)
            .collect();
        for bh in buffers {
            if let Some(b) = self.buffers.remove(&bh) {
                unsafe { (self.vk_destroy_buffer)(raw_dev, b.raw, ptr::null()) };
            }
        }
        let mems: Vec<u64> = self
            .memories
            .iter()
            .filter(|(_, m)| m.dev == dev_handle)
            .map(|(&h, _)| h)
            .collect();
        for mh in mems {
            if let Some(m) = self.memories.remove(&mh) {
                if m.mapped.is_some() {
                    unsafe { (self.vk_unmap_memory)(raw_dev, m.raw) };
                }
                unsafe { (self.vk_free_memory)(raw_dev, m.raw, ptr::null()) };
            }
        }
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
        vk_check("vkCreateShaderModule", rc)?;
        if raw_mod.is_null() {
            bail!("vkCreateShaderModule returned a null VkShaderModule");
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

    // -----------------------------------------------------------------------
    // Device / queue family / memory info
    // -----------------------------------------------------------------------

    pub fn physical_device_info(&self, phys_handle: u64) -> Result<PhysicalDeviceInfo> {
        let bytes = self.get_physical_device_properties_bytes(phys_handle)?;
        Ok(parse_physical_device_properties(&bytes)?)
    }

    pub fn queue_family_info(&self, phys_handle: u64) -> Result<Vec<QueueFamilyInfo>> {
        let (_, bytes) = self.get_queue_family_properties_bytes(phys_handle)?;
        Ok(parse_queue_family_properties(&bytes)?)
    }

    pub fn memory_properties(&self, phys_handle: u64) -> Result<MemoryProperties> {
        let Some(&raw_phys) = self.phys_devs.get(&phys_handle) else {
            bail!("unknown VkPhysicalDevice handle {phys_handle:#x}");
        };
        let mut buf = vec![0u8; VK_PHYSICAL_DEVICE_MEMORY_PROPERTIES_SIZE];
        unsafe { (self.vk_get_memory_props)(raw_phys, buf.as_mut_ptr()) };
        Ok(parse_memory_properties(&buf)?)
    }

    pub fn device_memory_properties(&self, dev_handle: u64) -> Result<&MemoryProperties> {
        self.device_memory_props
            .get(&dev_handle)
            .with_context(|| format!("unknown VkDevice handle {dev_handle:#x}"))
    }

    pub fn device_limits(&self, dev_handle: u64) -> Result<&DeviceLimits> {
        self.device_limits
            .get(&dev_handle)
            .with_context(|| format!("unknown VkDevice handle {dev_handle:#x}"))
    }

    fn raw_dev(&self, dev_handle: u64) -> Result<*mut c_void> {
        self.devices
            .get(&dev_handle)
            .copied()
            .with_context(|| format!("unknown VkDevice handle {dev_handle:#x}"))
    }

    // -----------------------------------------------------------------------
    // Buffers and images
    // -----------------------------------------------------------------------

    pub fn create_buffer(&mut self, dev_handle: u64, size: u64, usage: u32) -> Result<u64> {
        let raw_dev = self.raw_dev(dev_handle)?;
        if size == 0 {
            bail!("vkCreateBuffer: size must be greater than zero");
        }
        if usage == 0 || usage & !VK_BUFFER_USAGE_FLAG_BITS_ALL != 0 {
            bail!("vkCreateBuffer: invalid usage flags {usage:#x}");
        }
        let ci = VkBufferCreateInfo {
            s_type: VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            size,
            usage,
            sharing_mode: 0,
            queue_family_index_count: 0,
            p_queue_family_indices: ptr::null(),
        };
        let mut raw: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_buffer)(raw_dev, &ci, ptr::null(), &mut raw) };
        vk_check("vkCreateBuffer", rc)?;
        if raw.is_null() {
            bail!("vkCreateBuffer returned a null VkBuffer");
        }
        let mut reqs = VkMemoryRequirementsRaw::default();
        unsafe { (self.vk_get_buffer_mem_reqs)(raw_dev, raw, &mut reqs) };
        let h = self.next_handle;
        self.next_handle += 1;
        self.buffers.insert(
            h,
            RawBuffer {
                dev: dev_handle,
                raw,
                size,
                requirements: MemoryRequirements {
                    size: reqs.size,
                    alignment: reqs.alignment.max(1),
                    memory_type_bits: reqs.memory_type_bits,
                },
                memory: None,
            },
        );
        Ok(h)
    }

    pub fn destroy_buffer(&mut self, dev_handle: u64, buffer: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        match self.buffers.get(&buffer) {
            Some(b) if b.dev == dev_handle => {}
            Some(_) => bail!("VkBuffer {buffer:#x} does not belong to device {dev_handle:#x}"),
            None => return Ok(()),
        }
        if let Some(b) = self.buffers.remove(&buffer) {
            unsafe { (self.vk_destroy_buffer)(raw_dev, b.raw, ptr::null()) };
        }
        Ok(())
    }

    pub fn buffer_memory_requirements(&self, dev_handle: u64, buffer: u64) -> Result<MemoryRequirements> {
        let b = self
            .buffers
            .get(&buffer)
            .filter(|b| b.dev == dev_handle)
            .with_context(|| format!("unknown VkBuffer handle {buffer:#x}"))?;
        Ok(b.requirements)
    }

    pub fn create_image(&mut self, dev_handle: u64, desc: &ImageDesc) -> Result<u64> {
        let raw_dev = self.raw_dev(dev_handle)?;
        validate_image_desc(desc)?;
        let ci = VkImageCreateInfo {
            s_type: VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            image_type: 1,
            format: desc.format,
            extent: VkExtent3D { width: desc.width, height: desc.height, depth: 1 },
            mip_levels: 1,
            array_layers: 1,
            samples: 1,
            tiling: desc.tiling,
            usage: desc.usage,
            sharing_mode: 0,
            queue_family_index_count: 0,
            p_queue_family_indices: ptr::null(),
            initial_layout: desc.initial_layout,
        };
        let mut raw: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_image)(raw_dev, &ci, ptr::null(), &mut raw) };
        vk_check("vkCreateImage", rc)?;
        if raw.is_null() {
            bail!("vkCreateImage returned a null VkImage");
        }
        let mut reqs = VkMemoryRequirementsRaw::default();
        unsafe { (self.vk_get_image_mem_reqs)(raw_dev, raw, &mut reqs) };
        let h = self.next_handle;
        self.next_handle += 1;
        self.images.insert(
            h,
            RawImage {
                dev: dev_handle,
                raw,
                desc: *desc,
                requirements: MemoryRequirements {
                    size: reqs.size,
                    alignment: reqs.alignment.max(1),
                    memory_type_bits: reqs.memory_type_bits,
                },
                memory: None,
            },
        );
        Ok(h)
    }

    pub fn destroy_image(&mut self, dev_handle: u64, image: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        match self.images.get(&image) {
            Some(i) if i.dev == dev_handle => {}
            Some(_) => bail!("VkImage {image:#x} does not belong to device {dev_handle:#x}"),
            None => return Ok(()),
        }
        if let Some(i) = self.images.remove(&image) {
            unsafe { (self.vk_destroy_image)(raw_dev, i.raw, ptr::null()) };
        }
        Ok(())
    }

    pub fn image_memory_requirements(&self, dev_handle: u64, image: u64) -> Result<MemoryRequirements> {
        let i = self
            .images
            .get(&image)
            .filter(|i| i.dev == dev_handle)
            .with_context(|| format!("unknown VkImage handle {image:#x}"))?;
        Ok(i.requirements)
    }

    pub fn create_image_view(
        &mut self,
        dev_handle: u64,
        image: u64,
        format: u32,
        aspect_mask: u32,
    ) -> Result<u64> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let raw_image = self
            .images
            .get(&image)
            .filter(|i| i.dev == dev_handle)
            .map(|i| i.raw)
            .with_context(|| format!("unknown VkImage handle {image:#x}"))?;
        if aspect_mask == 0 || aspect_mask & !VK_IMAGE_ASPECT_FLAG_BITS_ALL != 0 {
            bail!("vkCreateImageView: invalid aspect mask {aspect_mask:#x}");
        }
        let ci = VkImageViewCreateInfo {
            s_type: VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            image: raw_image,
            view_type: VK_IMAGE_VIEW_TYPE_2D,
            format,
            components: [0; 4],
            subresource_range: VkImageSubresourceRangeRaw {
                aspect_mask,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            },
        };
        let mut raw: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_image_view)(raw_dev, &ci, ptr::null(), &mut raw) };
        vk_check("vkCreateImageView", rc)?;
        if raw.is_null() {
            bail!("vkCreateImageView returned a null VkImageView");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.image_views.insert(h, RawImageView { dev: dev_handle, image, raw, format });
        Ok(h)
    }

    pub fn destroy_image_view(&mut self, dev_handle: u64, view: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        if let Some(v) = self.image_views.get(&view) {
            if v.dev != dev_handle {
                bail!("VkImageView {view:#x} does not belong to device {dev_handle:#x}");
            }
        } else {
            return Ok(());
        }
        if let Some(v) = self.image_views.remove(&view) {
            unsafe { (self.vk_destroy_image_view)(raw_dev, v.raw, ptr::null()) };
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Memory allocation, binding, mapping, staging
    // -----------------------------------------------------------------------

    pub fn allocate_memory(&mut self, dev_handle: u64, size: u64, memory_type_index: u32) -> Result<u64> {
        let raw_dev = self.raw_dev(dev_handle)?;
        if size == 0 {
            bail!("vkAllocateMemory: allocationSize must be greater than zero");
        }
        let property_flags = self
            .device_memory_props
            .get(&dev_handle)
            .and_then(|p| p.memory_types.get(memory_type_index as usize))
            .map(|t| t.property_flags)
            .with_context(|| format!("vkAllocateMemory: memory type {memory_type_index} is not available"))?;
        let ai = VkMemoryAllocateInfo {
            s_type: VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
            p_next: ptr::null(),
            allocation_size: size,
            memory_type_index,
        };
        let mut raw: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_allocate_memory)(raw_dev, &ai, ptr::null(), &mut raw) };
        vk_check("vkAllocateMemory", rc)?;
        if raw.is_null() {
            bail!("vkAllocateMemory returned a null VkDeviceMemory");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.memories.insert(
            h,
            RawMemory { dev: dev_handle, raw, size, type_index: memory_type_index, property_flags, mapped: None },
        );
        Ok(h)
    }

    /// Pick a memory type matching `requirements` and allocate it.
    pub fn allocate_memory_for(
        &mut self,
        dev_handle: u64,
        requirements: MemoryRequirements,
        required_flags: u32,
    ) -> Result<u64> {
        let props = self.device_memory_props.get(&dev_handle).cloned().unwrap_or_default();
        let type_index = props
            .find_memory_type(requirements.memory_type_bits, required_flags)
            .with_context(|| {
                format!(
                    "no memory type matches bits {:#x} with required flags {required_flags:#x}",
                    requirements.memory_type_bits
                )
            })?;
        self.allocate_memory(dev_handle, requirements.size, type_index)
    }

    pub fn free_memory(&mut self, dev_handle: u64, memory: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let Some(m) = self.memories.get(&memory) else { return Ok(()) };
        if m.dev != dev_handle {
            bail!("VkDeviceMemory {memory:#x} does not belong to device {dev_handle:#x}");
        }
        if m.mapped.is_some() {
            bail!("vkFreeMemory: memory {memory:#x} is still mapped");
        }
        if self.buffers.values().any(|b| b.memory.map(|(m, _)| m) == Some(memory))
            || self.images.values().any(|i| i.memory.map(|(m, _)| m) == Some(memory))
        {
            bail!("vkFreeMemory: memory {memory:#x} is still bound to a buffer or image");
        }
        if let Some(m) = self.memories.remove(&memory) {
            unsafe { (self.vk_free_memory)(raw_dev, m.raw, ptr::null()) };
        }
        Ok(())
    }

    pub fn bind_buffer_memory(&mut self, dev_handle: u64, buffer: u64, memory: u64, offset: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let (raw_buf, reqs) = {
            let b = self
                .buffers
                .get(&buffer)
                .filter(|b| b.dev == dev_handle)
                .with_context(|| format!("unknown VkBuffer handle {buffer:#x}"))?;
            if b.memory.is_some() {
                bail!("vkBindBufferMemory: VkBuffer {buffer:#x} already has memory bound");
            }
            (b.raw, b.requirements)
        };
        let (raw_mem, size, type_index) = {
            let m = self
                .memories
                .get(&memory)
                .filter(|m| m.dev == dev_handle)
                .with_context(|| format!("unknown VkDeviceMemory handle {memory:#x}"))?;
            (m.raw, m.size, m.type_index)
        };
        validate_binding(reqs, memory, offset, size, type_index)?;
        let rc = unsafe { (self.vk_bind_buffer_memory)(raw_dev, raw_buf, raw_mem, offset) };
        vk_check("vkBindBufferMemory", rc)?;
        if let Some(b) = self.buffers.get_mut(&buffer) {
            b.memory = Some((memory, offset));
        }
        Ok(())
    }

    pub fn bind_image_memory(&mut self, dev_handle: u64, image: u64, memory: u64, offset: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let (raw_img, reqs) = {
            let i = self
                .images
                .get(&image)
                .filter(|i| i.dev == dev_handle)
                .with_context(|| format!("unknown VkImage handle {image:#x}"))?;
            if i.memory.is_some() {
                bail!("vkBindImageMemory: VkImage {image:#x} already has memory bound");
            }
            (i.raw, i.requirements)
        };
        let (raw_mem, size, type_index) = {
            let m = self
                .memories
                .get(&memory)
                .filter(|m| m.dev == dev_handle)
                .with_context(|| format!("unknown VkDeviceMemory handle {memory:#x}"))?;
            (m.raw, m.size, m.type_index)
        };
        validate_binding(reqs, memory, offset, size, type_index)?;
        let rc = unsafe { (self.vk_bind_image_memory)(raw_dev, raw_img, raw_mem, offset) };
        vk_check("vkBindImageMemory", rc)?;
        if let Some(i) = self.images.get_mut(&image) {
            i.memory = Some((memory, offset));
        }
        Ok(())
    }

    pub fn map_memory(&mut self, dev_handle: u64, memory: u64, offset: u64, size: u64) -> Result<u64> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let (raw_mem, alloc_size, property_flags, mapped) = {
            let m = self
                .memories
                .get(&memory)
                .filter(|m| m.dev == dev_handle)
                .with_context(|| format!("unknown VkDeviceMemory handle {memory:#x}"))?;
            (m.raw, m.size, m.property_flags, m.mapped.is_some())
        };
        if property_flags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT == 0 {
            bail!("vkMapMemory: memory {memory:#x} is not host-visible");
        }
        if mapped {
            bail!("vkMapMemory: memory {memory:#x} is already mapped");
        }
        let effective = validate_map_range(offset, size, alloc_size, "vkMapMemory")?;
        let mut ptr_out: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_map_memory)(raw_dev, raw_mem, offset, size, 0, &mut ptr_out) };
        vk_check("vkMapMemory", rc)?;
        if ptr_out.is_null() {
            bail!("vkMapMemory returned a null host pointer");
        }
        if let Some(m) = self.memories.get_mut(&memory) {
            m.mapped = Some(MappedAlloc { offset, size: effective, ptr: ptr_out });
        }
        Ok(ptr_out as u64)
    }

    pub fn unmap_memory(&mut self, dev_handle: u64, memory: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let (raw_mem, mapped) = {
            let m = self
                .memories
                .get(&memory)
                .filter(|m| m.dev == dev_handle)
                .with_context(|| format!("unknown VkDeviceMemory handle {memory:#x}"))?;
            (m.raw, m.mapped.is_some())
        };
        if !mapped {
            bail!("vkUnmapMemory: memory {memory:#x} is not mapped");
        }
        unsafe { (self.vk_unmap_memory)(raw_dev, raw_mem) };
        if let Some(m) = self.memories.get_mut(&memory) {
            m.mapped = None;
        }
        Ok(())
    }

    pub fn flush_mapped_memory_ranges(&mut self, dev_handle: u64, ranges: &[MappedRange]) -> Result<()> {
        self.mapped_range_op(dev_handle, ranges, true)
    }

    pub fn invalidate_mapped_memory_ranges(&mut self, dev_handle: u64, ranges: &[MappedRange]) -> Result<()> {
        self.mapped_range_op(dev_handle, ranges, false)
    }

    fn mapped_range_op(&mut self, dev_handle: u64, ranges: &[MappedRange], flush: bool) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let op = if flush { "vkFlushMappedMemoryRanges" } else { "vkInvalidateMappedMemoryRanges" };
        let mut raws = Vec::with_capacity(ranges.len());
        for r in ranges {
            let m = self
                .memories
                .get(&r.memory)
                .filter(|m| m.dev == dev_handle)
                .with_context(|| format!("{op}: unknown VkDeviceMemory handle {:#x}", r.memory))?;
            validate_mapped_range(r, m.size, m.mapped.as_ref().map(|x| (x.offset, x.size)), op)?;
            raws.push(VkMappedMemoryRange {
                s_type: VK_STRUCTURE_TYPE_MAPPED_MEMORY_RANGE,
                p_next: ptr::null(),
                memory: m.raw,
                offset: r.offset,
                size: r.size,
            });
        }
        if raws.is_empty() {
            return Ok(());
        }
        let rc = unsafe {
            if flush {
                (self.vk_flush_mapped_ranges)(raw_dev, raws.len() as u32, raws.as_ptr())
            } else {
                (self.vk_invalidate_mapped_ranges)(raw_dev, raws.len() as u32, raws.as_ptr())
            }
        };
        vk_check(op, rc)?;
        Ok(())
    }

    fn host_visible_binding(
        &self,
        dev_handle: u64,
        memory: u64,
        op: &'static str,
    ) -> Result<(MappedAlloc, bool)> {
        let m = self
            .memories
            .get(&memory)
            .filter(|m| m.dev == dev_handle)
            .with_context(|| format!("{op}: unknown VkDeviceMemory handle {memory:#x}"))?;
        if m.property_flags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT == 0 {
            bail!("{op}: memory {memory:#x} is not host-visible");
        }
        Ok((
            MappedAlloc { offset: m.mapped.as_ref().map(|x| x.offset).unwrap_or(0), size: m.mapped.as_ref().map(|x| x.size).unwrap_or(m.size), ptr: m.mapped.as_ref().map(|x| x.ptr).unwrap_or(ptr::null_mut()) },
            m.mapped.is_some(),
        ))
    }

    fn copy_into_binding(
        &mut self,
        dev_handle: u64,
        memory: u64,
        memory_offset: u64,
        alloc_offset: u64,
        data: &[u8],
        op: &'static str,
    ) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let (mapped, already_mapped) = self.host_visible_binding(dev_handle, memory, op)?;
        let coherent = self
            .memories
            .get(&memory)
            .map(|m| m.property_flags & VK_MEMORY_PROPERTY_HOST_COHERENT_BIT != 0)
            .unwrap_or(false);
        let abs_offset = alloc_offset + memory_offset;
        let mut temp_mapped = false;
        let ptr: *mut c_void = if already_mapped {
            if abs_offset < mapped.offset || abs_offset + data.len() as u64 > mapped.offset + mapped.size {
                bail!("{op}: range {abs_offset:#x}..+{} is outside the mapped range", data.len());
            }
            unsafe { (mapped.ptr as *mut u8).add((abs_offset - mapped.offset) as usize) as *mut c_void }
        } else {
            let raw_mem = self.memories[&memory].raw;
            let mut p: *mut c_void = ptr::null_mut();
            let rc = unsafe { (self.vk_map_memory)(raw_dev, raw_mem, 0, VK_WHOLE_SIZE, 0, &mut p) };
            vk_check("vkMapMemory", rc)?;
            if p.is_null() {
                bail!("{op}: vkMapMemory returned a null host pointer");
            }
            temp_mapped = true;
            unsafe { (p as *mut u8).add(abs_offset as usize) as *mut c_void }
        };
        unsafe { ptr::copy_nonoverlapping(data.as_ptr(), ptr as *mut u8, data.len()) };
        if !coherent && !data.is_empty() {
            let raw_mem = self.memories[&memory].raw;
            let range = VkMappedMemoryRange {
                s_type: VK_STRUCTURE_TYPE_MAPPED_MEMORY_RANGE,
                p_next: ptr::null(),
                memory: raw_mem,
                offset: abs_offset,
                size: data.len() as u64,
            };
            let rc = unsafe { (self.vk_flush_mapped_ranges)(raw_dev, 1, &range) };
            vk_check("vkFlushMappedMemoryRanges", rc)?;
        }
        if temp_mapped {
            unsafe { (self.vk_unmap_memory)(raw_dev, self.memories[&memory].raw) };
        }
        Ok(())
    }

    fn copy_out_of_binding(
        &mut self,
        dev_handle: u64,
        memory: u64,
        memory_offset: u64,
        alloc_offset: u64,
        len: usize,
        op: &'static str,
    ) -> Result<Vec<u8>> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let (mapped, already_mapped) = self.host_visible_binding(dev_handle, memory, op)?;
        let coherent = self
            .memories
            .get(&memory)
            .map(|m| m.property_flags & VK_MEMORY_PROPERTY_HOST_COHERENT_BIT != 0)
            .unwrap_or(false);
        let abs_offset = alloc_offset + memory_offset;
        let mut temp_mapped = false;
        let ptr: *const u8 = if already_mapped {
            if abs_offset < mapped.offset || abs_offset + len as u64 > mapped.offset + mapped.size {
                bail!("{op}: range {abs_offset:#x}..+{len} is outside the mapped range");
            }
            unsafe { (mapped.ptr as *const u8).add((abs_offset - mapped.offset) as usize) }
        } else {
            let raw_mem = self.memories[&memory].raw;
            if !coherent {
                let range = VkMappedMemoryRange {
                    s_type: VK_STRUCTURE_TYPE_MAPPED_MEMORY_RANGE,
                    p_next: ptr::null(),
                    memory: raw_mem,
                    offset: abs_offset,
                    size: len as u64,
                };
                let rc = unsafe { (self.vk_invalidate_mapped_ranges)(raw_dev, 1, &range) };
                vk_check("vkInvalidateMappedMemoryRanges", rc)?;
            }
            let mut p: *mut c_void = ptr::null_mut();
            let rc = unsafe { (self.vk_map_memory)(raw_dev, raw_mem, 0, VK_WHOLE_SIZE, 0, &mut p) };
            vk_check("vkMapMemory", rc)?;
            if p.is_null() {
                bail!("{op}: vkMapMemory returned a null host pointer");
            }
            temp_mapped = true;
            unsafe { (p as *const u8).add(abs_offset as usize) }
        };
        let mut out = vec![0u8; len];
        unsafe { ptr::copy_nonoverlapping(ptr, out.as_mut_ptr(), len) };
        if temp_mapped {
            unsafe { (self.vk_unmap_memory)(raw_dev, self.memories[&memory].raw) };
        }
        Ok(out)
    }

    pub fn staging_upload_buffer(&mut self, dev_handle: u64, buffer: u64, offset: u64, data: &[u8]) -> Result<()> {
        let op = "staging_upload_buffer";
        let (memory, memory_offset, buffer_size) = self.buffer_binding(dev_handle, buffer, op)?;
        let end = offset.checked_add(data.len() as u64).with_context(|| format!("{op}: offset overflow"))?;
        if end > buffer_size {
            bail!("{op}: range {offset:#x}..{end:#x} exceeds buffer size {buffer_size:#x}");
        }
        self.copy_into_binding(dev_handle, memory, offset, memory_offset, data, op)
    }

    pub fn staging_readback_buffer(&mut self, dev_handle: u64, buffer: u64, offset: u64, len: usize) -> Result<Vec<u8>> {
        let op = "staging_readback_buffer";
        let (memory, memory_offset, buffer_size) = self.buffer_binding(dev_handle, buffer, op)?;
        let end = offset.checked_add(len as u64).with_context(|| format!("{op}: offset overflow"))?;
        if end > buffer_size {
            bail!("{op}: range {offset:#x}..{end:#x} exceeds buffer size {buffer_size:#x}");
        }
        self.copy_out_of_binding(dev_handle, memory, offset, memory_offset, len, op)
    }

    fn buffer_binding(&self, dev_handle: u64, buffer: u64, op: &str) -> Result<(u64, u64, u64)> {
        let b = self
            .buffers
            .get(&buffer)
            .filter(|b| b.dev == dev_handle)
            .with_context(|| format!("{op}: unknown VkBuffer handle {buffer:#x}"))?;
        let (memory, mem_offset) = b
            .memory
            .with_context(|| format!("{op}: VkBuffer {buffer:#x} has no memory bound"))?;
        Ok((memory, mem_offset, b.size))
    }

    fn image_binding(&self, dev_handle: u64, image: u64, op: &str) -> Result<(u64, u64, ImageDesc)> {
        let i = self
            .images
            .get(&image)
            .filter(|i| i.dev == dev_handle)
            .with_context(|| format!("{op}: unknown VkImage handle {image:#x}"))?;
        let (memory, mem_offset) = i
            .memory
            .with_context(|| format!("{op}: VkImage {image:#x} has no memory bound"))?;
        Ok((memory, mem_offset, i.desc))
    }

    pub fn staging_upload_image(
        &mut self,
        dev_handle: u64,
        image: u64,
        data: &[u8],
        row_pitch: u32,
    ) -> Result<()> {
        let op = "staging_upload_image";
        let (memory, mem_offset, desc) = self.image_binding(dev_handle, image, op)?;
        if desc.tiling != VK_IMAGE_TILING_LINEAR {
            bail!("{op}: hardware staging upload requires a VK_IMAGE_TILING_LINEAR image");
        }
        let block = format_block_size(desc.format)
            .with_context(|| format!("{op}: unsupported image format {}", desc.format))?;
        let row_bytes = desc.width.checked_mul(block).with_context(|| format!("{op}: image row overflow"))?;
        let pitch = if row_pitch == 0 { row_bytes } else { row_pitch };
        if pitch < row_bytes {
            bail!("{op}: rowPitch {pitch} is smaller than the {row_bytes}-byte row");
        }
        let packed = packed_image_bytes(desc.width, desc.height, block)?;
        let need = (desc.height as u64 - 1) * pitch as u64 + row_bytes as u64;
        if (data.len() as u64) < need {
            bail!("{op}: data has {} bytes but {need} are required", data.len());
        }
        if pitch == row_bytes {
            return self.copy_into_binding(dev_handle, memory, 0, mem_offset, &data[..packed as usize], op);
        }
        let mut packed_data = Vec::with_capacity(packed as usize);
        for row in 0..desc.height as usize {
            let start = row * pitch as usize;
            packed_data.extend_from_slice(&data[start..start + row_bytes as usize]);
        }
        self.copy_into_binding(dev_handle, memory, 0, mem_offset, &packed_data, op)
    }

    pub fn staging_readback_image(&mut self, dev_handle: u64, image: u64) -> Result<Vec<u8>> {
        let op = "staging_readback_image";
        let (memory, mem_offset, desc) = self.image_binding(dev_handle, image, op)?;
        if desc.tiling != VK_IMAGE_TILING_LINEAR {
            bail!("{op}: hardware staging readback requires a VK_IMAGE_TILING_LINEAR image");
        }
        let block = format_block_size(desc.format)
            .with_context(|| format!("{op}: unsupported image format {}", desc.format))?;
        let packed = packed_image_bytes(desc.width, desc.height, block)?;
        self.copy_out_of_binding(dev_handle, memory, 0, mem_offset, packed as usize, op)
    }

    // -----------------------------------------------------------------------
    // Command pools, command buffers, barriers
    // -----------------------------------------------------------------------

    pub fn create_command_pool(&mut self, dev_handle: u64, queue_family_index: u32, flags: u32) -> Result<u64> {
        let raw_dev = self.raw_dev(dev_handle)?;
        if flags & !VK_COMMAND_POOL_CREATE_FLAG_BITS_ALL != 0 {
            bail!("vkCreateCommandPool: invalid flags {flags:#x}");
        }
        let ci = VkCommandPoolCreateInfo {
            s_type: VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
            p_next: ptr::null(),
            flags,
            queue_family_index,
        };
        let mut raw: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_command_pool)(raw_dev, &ci, ptr::null(), &mut raw) };
        vk_check("vkCreateCommandPool", rc)?;
        if raw.is_null() {
            bail!("vkCreateCommandPool returned a null VkCommandPool");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.command_pools.insert(h, RawCommandPool { dev: dev_handle, raw, family: queue_family_index, flags });
        Ok(h)
    }

    pub fn destroy_command_pool(&mut self, dev_handle: u64, pool: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        match self.command_pools.get(&pool) {
            Some(p) if p.dev == dev_handle => {}
            Some(_) => bail!("VkCommandPool {pool:#x} does not belong to device {dev_handle:#x}"),
            None => return Ok(()),
        }
        self.command_buffers.retain(|_, cb| cb.pool != pool);
        if let Some(p) = self.command_pools.remove(&pool) {
            unsafe { (self.vk_destroy_command_pool)(raw_dev, p.raw, ptr::null()) };
        }
        Ok(())
    }

    pub fn allocate_command_buffers(
        &mut self,
        dev_handle: u64,
        pool: u64,
        level: u32,
        count: u32,
    ) -> Result<Vec<u64>> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let (raw_pool, pool_has_recording) = self.command_pool_raw(dev_handle, pool)?;
        if level > VK_COMMAND_BUFFER_LEVEL_SECONDARY {
            bail!("vkAllocateCommandBuffers: invalid level {level}");
        }
        if count == 0 {
            bail!("vkAllocateCommandBuffers: commandBufferCount must be greater than zero");
        }
        if pool_has_recording {
            bail!("vkAllocateCommandBuffers: command pool {pool:#x} is in the recording state");
        }
        let ai = VkCommandBufferAllocateInfo {
            s_type: VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
            p_next: ptr::null(),
            command_pool: raw_pool,
            level,
            command_buffer_count: count,
        };
        let mut raws = vec![ptr::null_mut::<c_void>(); count as usize];
        let rc = unsafe { (self.vk_allocate_command_buffers)(raw_dev, &ai, raws.as_mut_ptr()) };
        vk_check("vkAllocateCommandBuffers", rc)?;
        let mut out = Vec::with_capacity(count as usize);
        for raw in raws {
            if raw.is_null() {
                bail!("vkAllocateCommandBuffers returned a null VkCommandBuffer");
            }
            let h = self.next_handle;
            self.next_handle += 1;
            self.command_buffers.insert(
                h,
                RawCommandBuffer {
                    dev: dev_handle,
                    pool,
                    raw,
                    level,
                    state: CommandBufferState::Initial,
                    usage: 0,
                    pending_queue: None,
                },
            );
            out.push(h);
        }
        Ok(out)
    }

    fn command_pool_raw(&self, dev_handle: u64, pool: u64) -> Result<(*mut c_void, bool)> {
        let p = self
            .command_pools
            .get(&pool)
            .filter(|p| p.dev == dev_handle)
            .with_context(|| format!("unknown VkCommandPool handle {pool:#x}"))?;
        let recording = self
            .command_buffers
            .values()
            .any(|cb| cb.pool == pool && cb.state == CommandBufferState::Recording);
        Ok((p.raw, recording))
    }

    pub fn free_command_buffers(&mut self, dev_handle: u64, pool: u64, buffers: &[u64]) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let (raw_pool, _) = self.command_pool_raw(dev_handle, pool)?;
        let mut raws = Vec::with_capacity(buffers.len());
        for &b in buffers {
            let cb = self
                .command_buffers
                .get(&b)
                .filter(|cb| cb.dev == dev_handle && cb.pool == pool)
                .with_context(|| format!("vkFreeCommandBuffers: unknown VkCommandBuffer handle {b:#x} for pool {pool:#x}"))?;
            if cb.state == CommandBufferState::Pending {
                bail!("vkFreeCommandBuffers: command buffer {b:#x} is still pending");
            }
            raws.push(cb.raw);
        }
        if raws.is_empty() {
            return Ok(());
        }
        unsafe { (self.vk_free_command_buffers)(raw_dev, raw_pool, raws.len() as u32, raws.as_ptr()) };
        for &b in buffers {
            self.command_buffers.remove(&b);
        }
        Ok(())
    }

    pub fn reset_command_pool(&mut self, dev_handle: u64, pool: u64, flags: u32) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let (raw_pool, _) = self.command_pool_raw(dev_handle, pool)?;
        if self
            .command_buffers
            .values()
            .any(|cb| cb.pool == pool && cb.state == CommandBufferState::Pending)
        {
            bail!("vkResetCommandPool: pool {pool:#x} still has pending command buffers");
        }
        let rc = unsafe { (self.vk_reset_command_pool)(raw_dev, raw_pool, flags) };
        vk_check("vkResetCommandPool", rc)?;
        for cb in self.command_buffers.values_mut() {
            if cb.pool == pool {
                cb.state = CommandBufferState::Initial;
                cb.usage = 0;
            }
        }
        Ok(())
    }

    pub fn reset_command_buffer(&mut self, dev_handle: u64, command_buffer: u64) -> Result<()> {
        let (raw_cb, pool) = {
            let cb = self
                .command_buffers
                .get(&command_buffer)
                .filter(|cb| cb.dev == dev_handle)
                .with_context(|| format!("unknown VkCommandBuffer handle {command_buffer:#x}"))?;
            if cb.state == CommandBufferState::Pending {
                bail!("vkResetCommandBuffer: command buffer {command_buffer:#x} is still pending");
            }
            (cb.raw, cb.pool)
        };
        let pool_flags = self
            .command_pools
            .get(&pool)
            .map(|p| p.flags)
            .with_context(|| format!("unknown VkCommandPool handle {pool:#x}"))?;
        if pool_flags & VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT == 0 {
            bail!("vkResetCommandBuffer: pool {pool:#x} was created without VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT");
        }
        let rc = unsafe { (self.vk_reset_command_buffer)(raw_cb, 0) };
        vk_check("vkResetCommandBuffer", rc)?;
        if let Some(cb) = self.command_buffers.get_mut(&command_buffer) {
            cb.state = CommandBufferState::Initial;
            cb.usage = 0;
        }
        Ok(())
    }

    pub fn begin_command_buffer(&mut self, dev_handle: u64, command_buffer: u64, usage: u32) -> Result<()> {
        let (raw_cb, pool, state) = {
            let cb = self
                .command_buffers
                .get(&command_buffer)
                .filter(|cb| cb.dev == dev_handle)
                .with_context(|| format!("unknown VkCommandBuffer handle {command_buffer:#x}"))?;
            (cb.raw, cb.pool, cb.state)
        };
        if state != CommandBufferState::Initial {
            bail!("vkBeginCommandBuffer: command buffer {command_buffer:#x} is in state {state:?}, expected Initial");
        }
        if usage & !VK_COMMAND_BUFFER_USAGE_FLAG_BITS_ALL != 0 {
            bail!("vkBeginCommandBuffer: invalid usage flags {usage:#x}");
        }
        if self
            .command_buffers
            .values()
            .any(|cb| cb.pool == pool && cb.state == CommandBufferState::Recording)
        {
            bail!("vkBeginCommandBuffer: pool {pool:#x} already has a command buffer in the recording state");
        }
        let bi = VkCommandBufferBeginInfo {
            s_type: VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
            p_next: ptr::null(),
            flags: usage,
            p_inheritance_info: ptr::null(),
        };
        let rc = unsafe { (self.vk_begin_command_buffer)(raw_cb, &bi) };
        vk_check("vkBeginCommandBuffer", rc)?;
        if let Some(cb) = self.command_buffers.get_mut(&command_buffer) {
            cb.state = CommandBufferState::Recording;
            cb.usage = usage;
        }
        Ok(())
    }

    pub fn end_command_buffer(&mut self, dev_handle: u64, command_buffer: u64) -> Result<()> {
        let (raw_cb, state) = {
            let cb = self
                .command_buffers
                .get(&command_buffer)
                .filter(|cb| cb.dev == dev_handle)
                .with_context(|| format!("unknown VkCommandBuffer handle {command_buffer:#x}"))?;
            (cb.raw, cb.state)
        };
        if state != CommandBufferState::Recording {
            bail!("vkEndCommandBuffer: command buffer {command_buffer:#x} is in state {state:?}, expected Recording");
        }
        let rc = unsafe { (self.vk_end_command_buffer)(raw_cb) };
        vk_check("vkEndCommandBuffer", rc)?;
        if let Some(cb) = self.command_buffers.get_mut(&command_buffer) {
            cb.state = CommandBufferState::Executable;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn cmd_pipeline_barrier(
        &mut self,
        dev_handle: u64,
        command_buffer: u64,
        src_stage_mask: u32,
        dst_stage_mask: u32,
        dependency_flags: u32,
        memory_barriers: &[MemoryBarrier],
        buffer_barriers: &[BufferBarrier],
        image_barriers: &[ImageBarrier],
    ) -> Result<()> {
        let (raw_cb, state) = {
            let cb = self
                .command_buffers
                .get(&command_buffer)
                .filter(|cb| cb.dev == dev_handle)
                .with_context(|| format!("unknown VkCommandBuffer handle {command_buffer:#x}"))?;
            (cb.raw, cb.state)
        };
        if state != CommandBufferState::Recording {
            bail!("vkCmdPipelineBarrier: command buffer {command_buffer:#x} is not recording (state {state:?})");
        }
        validate_barrier_flags(src_stage_mask, dst_stage_mask, dependency_flags)?;
        let mut mem_raw = Vec::with_capacity(memory_barriers.len());
        for m in memory_barriers {
            validate_access_mask(m.src_access_mask, "srcAccessMask")?;
            validate_access_mask(m.dst_access_mask, "dstAccessMask")?;
            mem_raw.push(VkMemoryBarrierRaw {
                s_type: VK_STRUCTURE_TYPE_MEMORY_BARRIER,
                p_next: ptr::null(),
                src_access_mask: m.src_access_mask,
                dst_access_mask: m.dst_access_mask,
            });
        }
        let mut buf_raw = Vec::with_capacity(buffer_barriers.len());
        for b in buffer_barriers {
            let buf = self
                .buffers
                .get(&b.buffer)
                .filter(|x| x.dev == dev_handle)
                .with_context(|| format!("vkCmdPipelineBarrier: unknown VkBuffer handle {:#x}", b.buffer))?;
            validate_buffer_barrier(b, buf.size)?;
            buf_raw.push(VkBufferMemoryBarrierRaw {
                s_type: VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER,
                p_next: ptr::null(),
                src_access_mask: b.src_access_mask,
                dst_access_mask: b.dst_access_mask,
                src_queue_family_index: b.src_queue_family,
                dst_queue_family_index: b.dst_queue_family,
                buffer: buf.raw,
                offset: b.offset,
                size: b.size,
            });
        }
        let mut img_raw = Vec::with_capacity(image_barriers.len());
        for im in image_barriers {
            let img = self
                .images
                .get(&im.image)
                .filter(|x| x.dev == dev_handle)
                .with_context(|| format!("vkCmdPipelineBarrier: unknown VkImage handle {:#x}", im.image))?;
            validate_image_barrier(im)?;
            img_raw.push(VkImageMemoryBarrierRaw {
                s_type: VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                p_next: ptr::null(),
                src_access_mask: im.src_access_mask,
                dst_access_mask: im.dst_access_mask,
                old_layout: im.old_layout,
                new_layout: im.new_layout,
                src_queue_family_index: im.src_queue_family,
                dst_queue_family_index: im.dst_queue_family,
                image: img.raw,
                subresource_range: VkImageSubresourceRangeRaw {
                    aspect_mask: im.aspect_mask,
                    base_mip_level: im.base_mip_level,
                    level_count: im.level_count,
                    base_array_layer: im.base_array_layer,
                    layer_count: im.layer_count,
                },
            });
        }
        unsafe {
            (self.vk_cmd_pipeline_barrier)(
                raw_cb,
                src_stage_mask,
                dst_stage_mask,
                dependency_flags,
                mem_raw.len() as u32,
                if mem_raw.is_empty() { ptr::null() } else { mem_raw.as_ptr() },
                buf_raw.len() as u32,
                if buf_raw.is_empty() { ptr::null() } else { buf_raw.as_ptr() },
                img_raw.len() as u32,
                if img_raw.is_empty() { ptr::null() } else { img_raw.as_ptr() },
            );
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Descriptor set layouts, pools, sets, updates
    // -----------------------------------------------------------------------

    pub fn create_descriptor_set_layout(
        &mut self,
        dev_handle: u64,
        bindings: &[DescriptorBinding],
    ) -> Result<u64> {
        let raw_dev = self.raw_dev(dev_handle)?;
        validate_descriptor_bindings(bindings).map_err(|e| anyhow::anyhow!("vkCreateDescriptorSetLayout: {e}"))?;
        let raw_bindings: Vec<VkDescriptorSetLayoutBindingRaw> = bindings
            .iter()
            .map(|b| VkDescriptorSetLayoutBindingRaw {
                binding: b.binding,
                descriptor_type: b.descriptor_type,
                descriptor_count: b.descriptor_count,
                stage_flags: b.stage_flags,
                p_immutable_samplers: ptr::null(),
            })
            .collect();
        let ci = VkDescriptorSetLayoutCreateInfo {
            s_type: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            binding_count: raw_bindings.len() as u32,
            p_bindings: if raw_bindings.is_empty() { ptr::null() } else { raw_bindings.as_ptr() },
        };
        let mut raw: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_descriptor_set_layout)(raw_dev, &ci, ptr::null(), &mut raw) };
        vk_check("vkCreateDescriptorSetLayout", rc)?;
        if raw.is_null() {
            bail!("vkCreateDescriptorSetLayout returned a null VkDescriptorSetLayout");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.descriptor_layouts.insert(
            h,
            RawDescriptorLayout { dev: dev_handle, raw, bindings: bindings.to_vec() },
        );
        Ok(h)
    }

    pub fn destroy_descriptor_set_layout(&mut self, dev_handle: u64, layout: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        match self.descriptor_layouts.get(&layout) {
            Some(l) if l.dev == dev_handle => {}
            Some(_) => bail!("VkDescriptorSetLayout {layout:#x} does not belong to device {dev_handle:#x}"),
            None => return Ok(()),
        }
        if self.descriptor_sets.values().any(|s| s.layout == layout) {
            bail!("vkDestroyDescriptorSetLayout: layout {layout:#x} is still in use by a descriptor set");
        }
        if let Some(l) = self.descriptor_layouts.remove(&layout) {
            unsafe { (self.vk_destroy_descriptor_set_layout)(raw_dev, l.raw, ptr::null()) };
        }
        Ok(())
    }

    pub fn create_descriptor_pool(
        &mut self,
        dev_handle: u64,
        sizes: &[(u32, u32)],
        max_sets: u32,
        flags: u32,
    ) -> Result<u64> {
        let raw_dev = self.raw_dev(dev_handle)?;
        if flags & !VK_DESCRIPTOR_POOL_CREATE_FLAG_BITS_ALL != 0 {
            bail!("vkCreateDescriptorPool: invalid flags {flags:#x}");
        }
        if max_sets == 0 {
            bail!("vkCreateDescriptorPool: maxSets must be greater than zero");
        }
        let raw_sizes: Vec<VkDescriptorPoolSizeRaw> = sizes
            .iter()
            .map(|&(ty, count)| {
                if ty > VK_DESCRIPTOR_TYPE_MAX {
                    bail!("vkCreateDescriptorPool: invalid descriptor type {ty}");
                }
                Ok(VkDescriptorPoolSizeRaw { ty, descriptor_count: count })
            })
            .collect::<Result<Vec<_>>>()?;
        let ci = VkDescriptorPoolCreateInfo {
            s_type: VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
            p_next: ptr::null(),
            flags,
            max_sets,
            pool_size_count: raw_sizes.len() as u32,
            p_pool_sizes: if raw_sizes.is_empty() { ptr::null() } else { raw_sizes.as_ptr() },
        };
        let mut raw: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_descriptor_pool)(raw_dev, &ci, ptr::null(), &mut raw) };
        vk_check("vkCreateDescriptorPool", rc)?;
        if raw.is_null() {
            bail!("vkCreateDescriptorPool returned a null VkDescriptorPool");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.descriptor_pools.insert(
            h,
            RawDescriptorPool { dev: dev_handle, raw, flags, max_sets, live_sets: Vec::new() },
        );
        Ok(h)
    }

    pub fn destroy_descriptor_pool(&mut self, dev_handle: u64, pool: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        match self.descriptor_pools.get(&pool) {
            Some(p) if p.dev == dev_handle => {}
            Some(_) => bail!("VkDescriptorPool {pool:#x} does not belong to device {dev_handle:#x}"),
            None => return Ok(()),
        }
        self.descriptor_sets.retain(|_, s| s.pool != pool);
        if let Some(p) = self.descriptor_pools.remove(&pool) {
            unsafe { (self.vk_destroy_descriptor_pool)(raw_dev, p.raw, ptr::null()) };
        }
        Ok(())
    }

    pub fn allocate_descriptor_sets(
        &mut self,
        dev_handle: u64,
        pool: u64,
        layout: u64,
        count: u32,
    ) -> Result<Vec<u64>> {
        let raw_dev = self.raw_dev(dev_handle)?;
        if count == 0 {
            bail!("vkAllocateDescriptorSets: descriptorSetCount must be greater than zero");
        }
        let (raw_pool, raw_layout, bindings) = {
            let p = self
                .descriptor_pools
                .get(&pool)
                .filter(|p| p.dev == dev_handle)
                .with_context(|| format!("unknown VkDescriptorPool handle {pool:#x}"))?;
            if p.live_sets.len() as u32 + count > p.max_sets {
                bail!("vkAllocateDescriptorSets: pool {pool:#x} would exceed maxSets {}", p.max_sets);
            }
            let l = self
                .descriptor_layouts
                .get(&layout)
                .filter(|l| l.dev == dev_handle)
                .with_context(|| format!("unknown VkDescriptorSetLayout handle {layout:#x}"))?;
            (p.raw, l.raw, l.bindings.clone())
        };
        let layouts = vec![raw_layout; count as usize];
        let ai = VkDescriptorSetAllocateInfo {
            s_type: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
            p_next: ptr::null(),
            descriptor_pool: raw_pool,
            descriptor_set_count: count,
            p_set_layouts: layouts.as_ptr(),
        };
        let mut raws = vec![ptr::null_mut::<c_void>(); count as usize];
        let rc = unsafe { (self.vk_allocate_descriptor_sets)(raw_dev, &ai, raws.as_mut_ptr()) };
        vk_check("vkAllocateDescriptorSets", rc)?;
        let mut out = Vec::with_capacity(count as usize);
        for raw in raws {
            if raw.is_null() {
                bail!("vkAllocateDescriptorSets returned a null VkDescriptorSet");
            }
            let h = self.next_handle;
            self.next_handle += 1;
            self.descriptor_sets.insert(
                h,
                RawDescriptorSet { dev: dev_handle, pool, layout, raw, bindings: bindings.clone() },
            );
            if let Some(p) = self.descriptor_pools.get_mut(&pool) {
                p.live_sets.push(h);
            }
            out.push(h);
        }
        Ok(out)
    }

    pub fn free_descriptor_sets(&mut self, dev_handle: u64, pool: u64, sets: &[u64]) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let (raw_pool, pool_flags) = {
            let p = self
                .descriptor_pools
                .get(&pool)
                .filter(|p| p.dev == dev_handle)
                .with_context(|| format!("unknown VkDescriptorPool handle {pool:#x}"))?;
            (p.raw, p.flags)
        };
        if pool_flags & VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT == 0 {
            bail!("vkFreeDescriptorSets: pool {pool:#x} was created without VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT");
        }
        let mut raws = Vec::with_capacity(sets.len());
        for &s in sets {
            let set = self
                .descriptor_sets
                .get(&s)
                .filter(|x| x.dev == dev_handle && x.pool == pool)
                .with_context(|| format!("vkFreeDescriptorSets: unknown VkDescriptorSet handle {s:#x} for pool {pool:#x}"))?;
            raws.push(set.raw);
        }
        if raws.is_empty() {
            return Ok(());
        }
        let rc = unsafe { (self.vk_free_descriptor_sets)(raw_dev, raw_pool, raws.len() as u32, raws.as_ptr()) };
        vk_check("vkFreeDescriptorSets", rc)?;
        for &s in sets {
            self.descriptor_sets.remove(&s);
        }
        if let Some(p) = self.descriptor_pools.get_mut(&pool) {
            p.live_sets.retain(|s| !sets.contains(s));
        }
        Ok(())
    }

    pub fn reset_descriptor_pool(&mut self, dev_handle: u64, pool: u64, flags: u32) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let raw_pool = {
            let p = self
                .descriptor_pools
                .get(&pool)
                .filter(|p| p.dev == dev_handle)
                .with_context(|| format!("unknown VkDescriptorPool handle {pool:#x}"))?;
            p.raw
        };
        let rc = unsafe { (self.vk_reset_descriptor_pool)(raw_dev, raw_pool, flags) };
        vk_check("vkResetDescriptorPool", rc)?;
        self.descriptor_sets.retain(|_, s| s.pool != pool);
        if let Some(p) = self.descriptor_pools.get_mut(&pool) {
            p.live_sets.clear();
        }
        Ok(())
    }

    pub fn update_descriptor_sets(&mut self, dev_handle: u64, writes: &[DescriptorWrite]) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        if writes.is_empty() {
            return Ok(());
        }
        let mut buf_infos: Vec<VkDescriptorBufferInfoRaw> = Vec::with_capacity(writes.len());
        let mut img_infos: Vec<VkDescriptorImageInfoRaw> = Vec::with_capacity(writes.len());
        enum InfoRef {
            Buffer(usize),
            Image(usize),
        }
        let mut refs: Vec<InfoRef> = Vec::with_capacity(writes.len());
        let mut kinds: Vec<u32> = Vec::with_capacity(writes.len());
        let mut set_raws: Vec<*mut c_void> = Vec::with_capacity(writes.len());
        for w in writes {
            let (set_raw, binding) = {
                let s = self
                    .descriptor_sets
                    .get(&w.set)
                    .filter(|s| s.dev == dev_handle)
                    .with_context(|| format!("vkUpdateDescriptorSets: unknown VkDescriptorSet handle {:#x}", w.set))?;
                let b = s
                    .bindings
                    .iter()
                    .find(|b| b.binding == w.binding)
                    .with_context(|| format!("vkUpdateDescriptorSets: binding {} is not part of the set layout", w.binding))?;
                (s.raw, *b)
            };
            if w.array_element >= binding.descriptor_count {
                bail!(
                    "vkUpdateDescriptorSets: arrayElement {} is out of range for binding {} (descriptorCount {})",
                    w.array_element,
                    w.binding,
                    binding.descriptor_count
                );
            }
            set_raws.push(set_raw);
            kinds.push(binding.descriptor_type);
            match binding.descriptor_type {
                VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER
                | VK_DESCRIPTOR_TYPE_STORAGE_BUFFER
                | VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER_DYNAMIC
                | VK_DESCRIPTOR_TYPE_STORAGE_BUFFER_DYNAMIC => {
                    let handle = w
                        .buffer
                        .with_context(|| format!("vkUpdateDescriptorSets: binding {} requires a buffer", w.binding))?;
                    let b = self
                        .buffers
                        .get(&handle)
                        .filter(|b| b.dev == dev_handle)
                        .with_context(|| format!("vkUpdateDescriptorSets: unknown VkBuffer handle {handle:#x}"))?;
                    if b.memory.is_none() {
                        bail!("vkUpdateDescriptorSets: buffer {handle:#x} has no memory bound");
                    }
                    validate_descriptor_buffer_range(w.offset, w.range, b.size, "vkUpdateDescriptorSets")?;
                    buf_infos.push(VkDescriptorBufferInfoRaw {
                        buffer: b.raw,
                        offset: w.offset,
                        range: w.range,
                    });
                    refs.push(InfoRef::Buffer(buf_infos.len() - 1));
                }
                VK_DESCRIPTOR_TYPE_SAMPLER => {
                    let sampler = w
                        .sampler
                        .with_context(|| format!("vkUpdateDescriptorSets: binding {} requires a sampler", w.binding))?;
                    let s = self
                        .samplers
                        .get(&sampler)
                        .filter(|s| s.dev == dev_handle)
                        .with_context(|| format!("vkUpdateDescriptorSets: unknown VkSampler handle {sampler:#x}"))?;
                    img_infos.push(VkDescriptorImageInfoRaw {
                        sampler: s.raw,
                        image_view: ptr::null_mut(),
                        image_layout: VK_IMAGE_LAYOUT_UNDEFINED,
                    });
                    refs.push(InfoRef::Image(img_infos.len() - 1));
                }
                VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER
                | VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE
                | VK_DESCRIPTOR_TYPE_STORAGE_IMAGE
                | VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT => {
                    let view = w
                        .image
                        .with_context(|| format!("vkUpdateDescriptorSets: binding {} requires an image view", w.binding))?;
                    let v = self
                        .image_views
                        .get(&view)
                        .filter(|v| v.dev == dev_handle)
                        .with_context(|| format!("vkUpdateDescriptorSets: unknown VkImageView handle {view:#x}"))?;
                    let sampler_raw = if binding.descriptor_type == VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER {
                        let sampler = w
                            .sampler
                            .with_context(|| format!("vkUpdateDescriptorSets: binding {} requires a sampler", w.binding))?;
                        self.samplers
                            .get(&sampler)
                            .filter(|s| s.dev == dev_handle)
                            .map(|s| s.raw)
                            .with_context(|| format!("vkUpdateDescriptorSets: unknown VkSampler handle {sampler:#x}"))?
                    } else {
                        ptr::null_mut()
                    };
                    if !is_valid_layout(w.image_layout) {
                        bail!("vkUpdateDescriptorSets: invalid image layout {}", w.image_layout);
                    }
                    validate_descriptor_image_layout(binding.descriptor_type, w.image_layout, "vkUpdateDescriptorSets")?;
                    img_infos.push(VkDescriptorImageInfoRaw {
                        sampler: sampler_raw,
                        image_view: v.raw,
                        image_layout: w.image_layout,
                    });
                    refs.push(InfoRef::Image(img_infos.len() - 1));
                }
                other => {
                    bail!("vkUpdateDescriptorSets: descriptor type {other} (texel buffers) is not supported by the hardware bridge");
                }
            }
        }
        let mut raw_writes = Vec::with_capacity(writes.len());
        for (i, w) in writes.iter().enumerate() {
            let (p_image, p_buffer) = match refs[i] {
                InfoRef::Buffer(idx) => (ptr::null(), &buf_infos[idx] as *const VkDescriptorBufferInfoRaw),
                InfoRef::Image(idx) => (&img_infos[idx] as *const VkDescriptorImageInfoRaw, ptr::null()),
            };
            raw_writes.push(VkWriteDescriptorSetRaw {
                s_type: VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
                p_next: ptr::null(),
                dst_set: set_raws[i],
                dst_binding: w.binding,
                dst_array_element: w.array_element,
                descriptor_count: 1,
                descriptor_type: kinds[i],
                p_image_info: p_image,
                p_buffer_info: p_buffer,
                p_texel_buffer_view: ptr::null(),
            });
        }
        unsafe {
            (self.vk_update_descriptor_sets)(raw_dev, raw_writes.len() as u32, raw_writes.as_ptr(), 0, ptr::null());
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Samplers
    // -----------------------------------------------------------------------

    pub fn create_sampler(&mut self, dev_handle: u64, desc: &SamplerDesc) -> Result<u64> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let max_aniso = self
            .device_limits
            .get(&dev_handle)
            .map(|l| l.max_sampler_anisotropy)
            .unwrap_or(16.0);
        validate_sampler(desc, max_aniso).map_err(|e| anyhow::anyhow!("vkCreateSampler: {e}"))?;
        let ci = VkSamplerCreateInfo {
            s_type: VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            mag_filter: desc.mag_filter,
            min_filter: desc.min_filter,
            mipmap_mode: desc.mipmap_mode,
            address_mode_u: desc.address_mode_u,
            address_mode_v: desc.address_mode_v,
            address_mode_w: desc.address_mode_w,
            mip_lod_bias: desc.mip_lod_bias,
            anisotropy_enable: desc.anisotropy_enable as u32,
            max_anisotropy: desc.max_anisotropy,
            compare_enable: desc.compare_enable as u32,
            compare_op: desc.compare_op,
            min_lod: desc.min_lod,
            max_lod: desc.max_lod,
            border_color: desc.border_color,
            unnormalized_coordinates: desc.unnormalized_coordinates as u32,
        };
        let mut raw: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_sampler)(raw_dev, &ci, ptr::null(), &mut raw) };
        vk_check("vkCreateSampler", rc)?;
        if raw.is_null() {
            bail!("vkCreateSampler returned a null VkSampler");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.samplers.insert(h, RawSampler { dev: dev_handle, raw });
        Ok(h)
    }

    pub fn destroy_sampler(&mut self, dev_handle: u64, sampler: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        match self.samplers.get(&sampler) {
            Some(s) if s.dev == dev_handle => {}
            Some(_) => bail!("VkSampler {sampler:#x} does not belong to device {dev_handle:#x}"),
            None => return Ok(()),
        }
        if let Some(s) = self.samplers.remove(&sampler) {
            unsafe { (self.vk_destroy_sampler)(raw_dev, s.raw, ptr::null()) };
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Fences and semaphores
    // -----------------------------------------------------------------------

    pub fn create_fence(&mut self, dev_handle: u64, signaled: bool) -> Result<u64> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let ci = VkFenceCreateInfo {
            s_type: VK_STRUCTURE_TYPE_FENCE_CREATE_INFO,
            p_next: ptr::null(),
            flags: if signaled { VK_FENCE_CREATE_SIGNALED_BIT } else { 0 },
        };
        let mut raw: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_fence)(raw_dev, &ci, ptr::null(), &mut raw) };
        vk_check("vkCreateFence", rc)?;
        if raw.is_null() {
            bail!("vkCreateFence returned a null VkFence");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.fences.insert(h, RawFence { dev: dev_handle, raw, signaled });
        Ok(h)
    }

    pub fn destroy_fence(&mut self, dev_handle: u64, fence: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        match self.fences.get(&fence) {
            Some(f) if f.dev == dev_handle => {}
            Some(_) => bail!("VkFence {fence:#x} does not belong to device {dev_handle:#x}"),
            None => return Ok(()),
        }
        if let Some(f) = self.fences.remove(&fence) {
            unsafe { (self.vk_destroy_fence)(raw_dev, f.raw, ptr::null()) };
        }
        Ok(())
    }

    pub fn reset_fences(&mut self, dev_handle: u64, fences: &[u64]) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let mut raws = Vec::with_capacity(fences.len());
        for &f in fences {
            let fence = self
                .fences
                .get(&f)
                .filter(|x| x.dev == dev_handle)
                .with_context(|| format!("vkResetFences: unknown VkFence handle {f:#x}"))?;
            raws.push(fence.raw);
        }
        if raws.is_empty() {
            return Ok(());
        }
        let rc = unsafe { (self.vk_reset_fences)(raw_dev, raws.len() as u32, raws.as_ptr()) };
        vk_check("vkResetFences", rc)?;
        for &f in fences {
            if let Some(fence) = self.fences.get_mut(&f) {
                fence.signaled = false;
            }
        }
        Ok(())
    }

    pub fn wait_for_fences(
        &mut self,
        dev_handle: u64,
        fences: &[u64],
        wait_all: bool,
        timeout_ns: u64,
    ) -> VkResult<()> {
        let raw_dev = self.raw_dev(dev_handle).map_err(|e| {
            VkFailure::new("vkWaitForFences", VK_ERROR_INITIALIZATION_FAILED, format!("{e:#}"))
        })?;
        let mut raws = Vec::with_capacity(fences.len());
        for &f in fences {
            let fence = self
                .fences
                .get(&f)
                .filter(|x| x.dev == dev_handle)
                .ok_or_else(|| VkFailure::new("vkWaitForFences", VK_ERROR_VALIDATION_FAILED_EXT, format!("unknown VkFence handle {f:#x}")))?;
            raws.push(fence.raw);
        }
        if raws.is_empty() {
            return Ok(());
        }
        let rc = unsafe {
            (self.vk_wait_for_fences)(raw_dev, raws.len() as u32, raws.as_ptr(), wait_all as u32, timeout_ns)
        };
        if rc == VK_SUCCESS {
            for &f in fences {
                if let Some(fence) = self.fences.get_mut(&f) {
                    fence.signaled = true;
                }
            }
            Ok(())
        } else {
            Err(VkFailure::new("vkWaitForFences", rc, ""))
        }
    }

    pub fn get_fence_status(&mut self, dev_handle: u64, fence_handle: u64) -> VkResult<()> {
        let raw_dev = self.raw_dev(dev_handle).map_err(|e| {
            VkFailure::new("vkGetFenceStatus", VK_ERROR_INITIALIZATION_FAILED, format!("{e:#}"))
        })?;
        let (raw_fence, _) = {
            let f = self
                .fences
                .get(&fence_handle)
                .filter(|x| x.dev == dev_handle)
                .ok_or_else(|| VkFailure::new("vkGetFenceStatus", VK_ERROR_VALIDATION_FAILED_EXT, format!("unknown VkFence handle {fence_handle:#x}")))?;
            (f.raw, f.signaled)
        };
        let rc = unsafe { (self.vk_get_fence_status)(raw_dev, raw_fence) };
        if rc == VK_SUCCESS {
            Ok(())
        } else {
            Err(VkFailure::new("vkGetFenceStatus", rc, ""))
        }
    }

    pub fn create_semaphore(&mut self, dev_handle: u64) -> Result<u64> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let ci = VkSemaphoreCreateInfo { s_type: VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO, p_next: ptr::null(), flags: 0 };
        let mut raw: *mut c_void = ptr::null_mut();
        let rc = unsafe { (self.vk_create_semaphore)(raw_dev, &ci, ptr::null(), &mut raw) };
        vk_check("vkCreateSemaphore", rc)?;
        if raw.is_null() {
            bail!("vkCreateSemaphore returned a null VkSemaphore");
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.semaphores.insert(h, RawSemaphore { dev: dev_handle, raw, signaled: false });
        Ok(h)
    }

    pub fn destroy_semaphore(&mut self, dev_handle: u64, semaphore: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        match self.semaphores.get(&semaphore) {
            Some(s) if s.dev == dev_handle => {}
            Some(_) => bail!("VkSemaphore {semaphore:#x} does not belong to device {dev_handle:#x}"),
            None => return Ok(()),
        }
        if let Some(s) = self.semaphores.remove(&semaphore) {
            unsafe { (self.vk_destroy_semaphore)(raw_dev, s.raw, ptr::null()) };
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Queue submission and idle waits
    // -----------------------------------------------------------------------

    pub fn queue_submit(
        &mut self,
        dev_handle: u64,
        queue_handle: u64,
        submits: &[SubmitInfo],
        fence: Option<u64>,
    ) -> Result<()> {
        let raw_queue = self
            .queues
            .get(&queue_handle)
            .copied()
            .with_context(|| format!("vkQueueSubmit: unknown VkQueue handle {queue_handle:#x}"))?;
        let raw_fence = match fence {
            Some(f) => {
                let fe = self
                    .fences
                    .get(&f)
                    .filter(|x| x.dev == dev_handle)
                    .with_context(|| format!("vkQueueSubmit: unknown VkFence handle {f:#x}"))?;
                if fe.signaled {
                    bail!("vkQueueSubmit: fence {f:#x} is already signaled");
                }
                fe.raw
            }
            None => ptr::null_mut(),
        };
        let mut wait_sem_raws: Vec<Vec<*mut c_void>> = Vec::with_capacity(submits.len());
        let mut cb_raws: Vec<Vec<*mut c_void>> = Vec::with_capacity(submits.len());
        let mut sig_sem_raws: Vec<Vec<*mut c_void>> = Vec::with_capacity(submits.len());
        let mut pending_cbs: Vec<u64> = Vec::new();
        for s in submits {
            if s.wait_semaphores.len() != s.wait_stage_masks.len() {
                bail!("vkQueueSubmit: waitSemaphoreCount != waitDstStageMask count");
            }
            for &m in &s.wait_stage_masks {
                validate_stage_mask(m, "vkQueueSubmit waitDstStageMask")?;
            }
            let mut waits = Vec::with_capacity(s.wait_semaphores.len());
            for &sem in &s.wait_semaphores {
                let e = self
                    .semaphores
                    .get(&sem)
                    .filter(|x| x.dev == dev_handle)
                    .with_context(|| format!("vkQueueSubmit: unknown VkSemaphore handle {sem:#x}"))?;
                waits.push(e.raw);
            }
            let mut cbs = Vec::with_capacity(s.command_buffers.len());
            for &cbh in &s.command_buffers {
                let cb = self
                    .command_buffers
                    .get(&cbh)
                    .filter(|x| x.dev == dev_handle)
                    .with_context(|| format!("vkQueueSubmit: unknown VkCommandBuffer handle {cbh:#x}"))?;
                match cb.state {
                    CommandBufferState::Executable => {}
                    CommandBufferState::Pending
                        if cb.usage & VK_COMMAND_BUFFER_USAGE_SIMULTANEOUS_USE_BIT != 0 => {}
                    other => bail!(
                        "vkQueueSubmit: command buffer {cbh:#x} is in state {other:?}, expected Executable"
                    ),
                }
                let pool_family = self
                    .command_pools
                    .get(&cb.pool)
                    .map(|p| p.family)
                    .with_context(|| format!("vkQueueSubmit: unknown pool handle {:#x}", cb.pool))?;
                let _ = pool_family;
                cbs.push(cb.raw);
                pending_cbs.push(cbh);
            }
            let mut sigs = Vec::with_capacity(s.signal_semaphores.len());
            for &sem in &s.signal_semaphores {
                let e = self
                    .semaphores
                    .get(&sem)
                    .filter(|x| x.dev == dev_handle)
                    .with_context(|| format!("vkQueueSubmit: unknown VkSemaphore handle {sem:#x}"))?;
                if e.signaled {
                    bail!("vkQueueSubmit: signal semaphore {sem:#x} is already signaled");
                }
                sigs.push(e.raw);
            }
            wait_sem_raws.push(waits);
            cb_raws.push(cbs);
            sig_sem_raws.push(sigs);
        }
        let raws: Vec<VkSubmitInfoRaw> = submits
            .iter()
            .enumerate()
            .map(|(i, s)| VkSubmitInfoRaw {
                s_type: VK_STRUCTURE_TYPE_SUBMIT_INFO,
                p_next: ptr::null(),
                wait_semaphore_count: wait_sem_raws[i].len() as u32,
                p_wait_semaphores: if wait_sem_raws[i].is_empty() { ptr::null() } else { wait_sem_raws[i].as_ptr() },
                p_wait_dst_stage_mask: if s.wait_stage_masks.is_empty() { ptr::null() } else { s.wait_stage_masks.as_ptr() },
                command_buffer_count: cb_raws[i].len() as u32,
                p_command_buffers: if cb_raws[i].is_empty() { ptr::null() } else { cb_raws[i].as_ptr() },
                signal_semaphore_count: sig_sem_raws[i].len() as u32,
                p_signal_semaphores: if sig_sem_raws[i].is_empty() { ptr::null() } else { sig_sem_raws[i].as_ptr() },
            })
            .collect();
        let rc = unsafe {
            (self.vk_queue_submit)(
                raw_queue,
                raws.len() as u32,
                if raws.is_empty() { ptr::null() } else { raws.as_ptr() },
                raw_fence,
            )
        };
        vk_check("vkQueueSubmit", rc)?;
        for s in submits {
            for &sem in &s.wait_semaphores {
                if let Some(e) = self.semaphores.get_mut(&sem) {
                    e.signaled = false;
                }
            }
            for &sem in &s.signal_semaphores {
                if let Some(e) = self.semaphores.get_mut(&sem) {
                    e.signaled = true;
                }
            }
        }
        for cbh in pending_cbs {
            if let Some(cb) = self.command_buffers.get_mut(&cbh) {
                cb.state = CommandBufferState::Pending;
                cb.pending_queue = Some(queue_handle);
            }
        }
        if let Some(f) = fence {
            if let Some(fe) = self.fences.get_mut(&f) {
                fe.signaled = true;
            }
        }
        Ok(())
    }

    pub fn queue_wait_idle(&mut self, dev_handle: u64, queue_handle: u64) -> Result<()> {
        let raw_queue = self
            .queues
            .get(&queue_handle)
            .copied()
            .with_context(|| format!("vkQueueWaitIdle: unknown VkQueue handle {queue_handle:#x}"))?;
        let _ = self.raw_dev(dev_handle)?;
        let rc = unsafe { (self.vk_queue_wait_idle)(raw_queue) };
        vk_check("vkQueueWaitIdle", rc)?;
        for cb in self.command_buffers.values_mut() {
            if cb.dev == dev_handle && cb.pending_queue == Some(queue_handle) {
                cb.state = CommandBufferState::Executable;
                cb.pending_queue = None;
            }
        }
        Ok(())
    }

    pub fn device_wait_idle(&mut self, dev_handle: u64) -> Result<()> {
        let raw_dev = self.raw_dev(dev_handle)?;
        let rc = unsafe { (self.vk_device_wait_idle)(raw_dev) };
        vk_check("vkDeviceWaitIdle", rc)?;
        for cb in self.command_buffers.values_mut() {
            if cb.dev == dev_handle && cb.state == CommandBufferState::Pending {
                cb.state = CommandBufferState::Executable;
                cb.pending_queue = None;
            }
        }
        Ok(())
    }
}

impl Drop for VulkanHostBridge {
    fn drop(&mut self) {
        let devs: Vec<(u64, *mut c_void)> = self.devices.drain().collect();
        for (dev_handle, raw_dev) in devs {
            self.release_device_resources(dev_handle, raw_dev);
            unsafe { (self.vk_destroy_device)(raw_dev, ptr::null()) };
        }
        self.queues.clear();
        let raws: Vec<*mut c_void> = self.instances.drain().map(|(_, v)| v).collect();
        for raw in raws {
            unsafe { (self.vk_destroy_instance)(raw, ptr::null()) };
        }
    }
}

// ---------------------------------------------------------------------------
// Validation helpers shared by the hardware bridge and the software model
// ---------------------------------------------------------------------------

fn software_device_limits() -> DeviceLimits {
    DeviceLimits {
        max_image_dimension_1d: 4096,
        max_image_dimension_2d: 4096,
        max_image_dimension_3d: 1024,
        max_image_dimension_cube: 4096,
        max_image_array_layers: 256,
        max_memory_allocation_count: 4096,
        max_sampler_allocation_count: 1024,
        buffer_image_granularity: 1024,
        sparse_address_space_size: 0,
        max_bound_descriptor_sets: 8,
        max_per_stage_descriptor_samplers: 16,
        max_per_stage_descriptor_uniform_buffers: 12,
        max_per_stage_descriptor_storage_buffers: 8,
        max_per_stage_descriptor_sampled_images: 64,
        max_per_stage_descriptor_storage_images: 8,
        max_vertex_input_attributes: 16,
        max_vertex_input_bindings: 16,
        max_compute_shared_memory_size: 16384,
        max_compute_work_group_count: [65535, 65535, 65535],
        max_compute_work_group_invocations: 64,
        max_compute_work_group_size: [64, 64, 64],
        max_draw_indexed_index_value: 0xFFFF,
        max_sampler_anisotropy: 16.0,
        min_memory_map_alignment: 64,
        min_uniform_buffer_offset_alignment: 256,
        min_storage_buffer_offset_alignment: 256,
        max_framebuffer_width: 4096,
        max_framebuffer_height: 4096,
        max_framebuffer_layers: 1,
        max_color_attachments: 4,
        timestamp_period: 1.0,
        optimal_buffer_copy_offset_alignment: 4,
        non_coherent_atom_size: 64,
    }
}

fn validate_image_desc(desc: &ImageDesc) -> Result<()> {
    if desc.width == 0 || desc.height == 0 {
        bail!("vkCreateImage: width and height must be greater than zero");
    }
    if format_block_size(desc.format).is_none() {
        bail!("vkCreateImage: unsupported format {}", desc.format);
    }
    if desc.usage == 0 || desc.usage & !VK_IMAGE_USAGE_FLAG_BITS_ALL != 0 {
        bail!("vkCreateImage: invalid usage flags {:#x}", desc.usage);
    }
    if desc.tiling > VK_IMAGE_TILING_LINEAR {
        bail!("vkCreateImage: invalid tiling {}", desc.tiling);
    }
    if !is_valid_layout(desc.initial_layout) {
        bail!("vkCreateImage: invalid initial layout {}", desc.initial_layout);
    }
    Ok(())
}

fn validate_binding(
    reqs: MemoryRequirements,
    memory: u64,
    offset: u64,
    alloc_size: u64,
    type_index: u32,
) -> Result<()> {
    if type_index >= 32 || reqs.memory_type_bits & (1 << type_index) == 0 {
        bail!(
            "memory type {type_index} is not allowed by memoryTypeBits {:#x}",
            reqs.memory_type_bits
        );
    }
    let align = reqs.alignment.max(1);
    if offset % align != 0 {
        bail!("memory offset {offset:#x} is not aligned to {align}");
    }
    let end = offset
        .checked_add(reqs.size)
        .with_context(|| "memory binding range overflow".to_string())?;
    if end > alloc_size {
        bail!(
            "binding needs {end:#x} bytes but VkDeviceMemory {memory:#x} only has {alloc_size:#x}"
        );
    }
    Ok(())
}

fn validate_map_range(offset: u64, size: u64, alloc_size: u64, op: &'static str) -> Result<u64> {
    if offset >= alloc_size {
        bail!("{op}: offset {offset:#x} is not less than allocation size {alloc_size:#x}");
    }
    if size == VK_WHOLE_SIZE {
        return Ok(alloc_size - offset);
    }
    if size == 0 {
        bail!("{op}: size must be greater than zero or VK_WHOLE_SIZE");
    }
    let end = offset.checked_add(size).with_context(|| format!("{op}: range overflow"))?;
    if end > alloc_size {
        bail!("{op}: range {offset:#x}..{end:#x} exceeds allocation size {alloc_size:#x}");
    }
    Ok(size)
}

fn validate_mapped_range(
    r: &MappedRange,
    alloc_size: u64,
    mapped: Option<(u64, u64)>,
    op: &'static str,
) -> Result<()> {
    let Some((map_off, map_size)) = mapped else {
        bail!("{op}: memory {:#x} is not mapped", r.memory);
    };
    if r.offset >= alloc_size {
        bail!("{op}: offset {:#x} is not less than allocation size {alloc_size:#x}", r.offset);
    }
    let end = if r.size == VK_WHOLE_SIZE {
        alloc_size
    } else {
        if r.size == 0 {
            bail!("{op}: size must be greater than zero or VK_WHOLE_SIZE");
        }
        r.offset.checked_add(r.size).with_context(|| format!("{op}: range overflow"))?
    };
    if end > alloc_size {
        bail!("{op}: range {:#x}..{end:#x} exceeds allocation size {alloc_size:#x}", r.offset);
    }
    if r.offset < map_off || end > map_off + map_size {
        bail!(
            "{op}: range {:#x}..{end:#x} is outside the mapped range {map_off:#x}..{:#x}",
            r.offset,
            map_off + map_size
        );
    }
    Ok(())
}

fn packed_image_bytes(width: u32, height: u32, block: u32) -> Result<u64> {
    (width as u64)
        .checked_mul(height as u64)
        .and_then(|px| px.checked_mul(block as u64))
        .with_context(|| "image byte size overflow".to_string())
}

fn validate_stage_mask(mask: u32, op: &str) -> Result<()> {
    if mask == 0 || mask & !VK_PIPELINE_STAGE_FLAG_BITS_ALL != 0 {
        bail!("{op}: invalid pipeline stage mask {mask:#x}");
    }
    Ok(())
}

fn validate_access_mask(mask: u32, name: &str) -> Result<()> {
    if mask & !VK_ACCESS_FLAG_BITS_ALL != 0 {
        bail!("{name}: invalid access mask {mask:#x}");
    }
    Ok(())
}

fn validate_barrier_flags(src_stage_mask: u32, dst_stage_mask: u32, dependency_flags: u32) -> Result<()> {
    validate_stage_mask(src_stage_mask, "vkCmdPipelineBarrier srcStageMask")?;
    validate_stage_mask(dst_stage_mask, "vkCmdPipelineBarrier dstStageMask")?;
    if dependency_flags & !VK_DEPENDENCY_FLAG_BITS_ALL != 0 {
        bail!("vkCmdPipelineBarrier: invalid dependency flags {dependency_flags:#x}");
    }
    Ok(())
}

fn validate_queue_family_index(idx: u32, op: &str) -> Result<()> {
    if idx != VK_QUEUE_FAMILY_IGNORED && idx >= 0xFFFF_FFFE {
        bail!("{op}: invalid queue family index {idx:#x}");
    }
    Ok(())
}

fn validate_buffer_barrier(b: &BufferBarrier, buffer_size: u64) -> Result<()> {
    validate_access_mask(b.src_access_mask, "buffer barrier srcAccessMask")?;
    validate_access_mask(b.dst_access_mask, "buffer barrier dstAccessMask")?;
    validate_queue_family_index(b.src_queue_family, "buffer barrier srcQueueFamilyIndex")?;
    validate_queue_family_index(b.dst_queue_family, "buffer barrier dstQueueFamilyIndex")?;
    if (b.src_queue_family == VK_QUEUE_FAMILY_IGNORED) != (b.dst_queue_family == VK_QUEUE_FAMILY_IGNORED) {
        bail!("buffer barrier: srcQueueFamilyIndex and dstQueueFamilyIndex must both be IGNORED or both valid");
    }
    if b.offset >= buffer_size {
        bail!("buffer barrier: offset {:#x} is not less than buffer size {buffer_size:#x}", b.offset);
    }
    if b.size != VK_WHOLE_SIZE {
        if b.size == 0 {
            bail!("buffer barrier: size must be greater than zero or VK_WHOLE_SIZE");
        }
        let end = b.offset.checked_add(b.size).with_context(|| "buffer barrier: range overflow")?;
        if end > buffer_size {
            bail!("buffer barrier: range {:#x}..{end:#x} exceeds buffer size {buffer_size:#x}", b.offset);
        }
    }
    Ok(())
}

fn validate_image_barrier(im: &ImageBarrier) -> Result<()> {
    validate_access_mask(im.src_access_mask, "image barrier srcAccessMask")?;
    validate_access_mask(im.dst_access_mask, "image barrier dstAccessMask")?;
    if !is_valid_layout(im.old_layout) {
        bail!("image barrier: invalid oldLayout {}", im.old_layout);
    }
    if !is_valid_layout(im.new_layout) {
        bail!("image barrier: invalid newLayout {}", im.new_layout);
    }
    if im.aspect_mask == 0 || im.aspect_mask & !VK_IMAGE_ASPECT_FLAG_BITS_ALL != 0 {
        bail!("image barrier: invalid aspect mask {:#x}", im.aspect_mask);
    }
    if im.level_count == 0 || im.layer_count == 0 {
        bail!("image barrier: levelCount and layerCount must be greater than zero");
    }
    validate_queue_family_index(im.src_queue_family, "image barrier srcQueueFamilyIndex")?;
    validate_queue_family_index(im.dst_queue_family, "image barrier dstQueueFamilyIndex")?;
    if (im.src_queue_family == VK_QUEUE_FAMILY_IGNORED) != (im.dst_queue_family == VK_QUEUE_FAMILY_IGNORED) {
        bail!("image barrier: srcQueueFamilyIndex and dstQueueFamilyIndex must both be IGNORED or both valid");
    }
    Ok(())
}

fn validate_descriptor_buffer_range(offset: u64, range: u64, buffer_size: u64, op: &str) -> Result<()> {
    if offset >= buffer_size {
        bail!("{op}: descriptor buffer offset {offset:#x} is not less than buffer size {buffer_size:#x}");
    }
    if range != VK_WHOLE_SIZE {
        if range == 0 {
            bail!("{op}: descriptor buffer range must be greater than zero or VK_WHOLE_SIZE");
        }
        let end = offset.checked_add(range).with_context(|| format!("{op}: descriptor range overflow"))?;
        if end > buffer_size {
            bail!("{op}: descriptor range {offset:#x}..{end:#x} exceeds buffer size {buffer_size:#x}");
        }
    }
    Ok(())
}

fn validate_descriptor_image_layout(descriptor_type: u32, layout: u32, op: &str) -> Result<()> {
    match descriptor_type {
        VK_DESCRIPTOR_TYPE_SAMPLER => Ok(()),
        VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER
        | VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE
        | VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT => {
            if layout != VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL && layout != VK_IMAGE_LAYOUT_GENERAL {
                bail!("{op}: sampled/input attachment descriptors require SHADER_READ_ONLY_OPTIMAL or GENERAL layout");
            }
            Ok(())
        }
        VK_DESCRIPTOR_TYPE_STORAGE_IMAGE => {
            if layout != VK_IMAGE_LAYOUT_GENERAL {
                bail!("{op}: storage image descriptors require GENERAL layout");
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// SoftwareVulkan: GPU-free Vulkan 1.0 state machine
// ---------------------------------------------------------------------------

#[allow(dead_code)]
struct SoftInstance {
    api_version: u32,
    app_name: String,
}

struct SoftPhysDev {
    instance: u64,
}

#[allow(dead_code)]
struct SoftDevice {
    phys: u64,
    families: Vec<u32>,
    heap_used: Vec<u64>,
}

struct SoftQueue {
    dev: u64,
    family: u32,
    #[allow(dead_code)]
    index: u32,
}

struct SoftBuffer {
    dev: u64,
    size: u64,
    #[allow(dead_code)]
    usage: u32,
    memory: Option<(u64, u64)>,
}

struct SoftImage {
    dev: u64,
    desc: ImageDesc,
    memory: Option<(u64, u64)>,
    layout: u32,
}

struct SoftImageView {
    dev: u64,
    image: u64,
    #[allow(dead_code)]
    format: u32,
    #[allow(dead_code)]
    aspect_mask: u32,
}

struct SoftMemory {
    dev: u64,
    size: u64,
    type_index: u32,
    property_flags: u32,
    heap_index: u32,
    mapped: Option<(u64, u64)>,
    data: Option<Vec<u8>>,
}

struct SoftCommandPool {
    dev: u64,
    family: u32,
    flags: u32,
}

#[allow(dead_code)]
struct SoftCommandBuffer {
    dev: u64,
    pool: u64,
    level: u32,
    state: CommandBufferState,
    usage: u32,
    barriers_recorded: u32,
    pending_queue: Option<u64>,
    pending_fence: Option<u64>,
}

struct SoftDescriptorPool {
    dev: u64,
    flags: u32,
    max_sets: u32,
    remaining: HashMap<u32, u32>,
    sets: Vec<u64>,
}

struct SoftDescriptorSet {
    dev: u64,
    pool: u64,
    layout: u64,
    bindings: Vec<DescriptorBinding>,
    writes: HashMap<(u32, u32), DescriptorWrite>,
}

struct SoftFence {
    dev: u64,
    signaled: bool,
}

struct SoftSemaphore {
    dev: u64,
    signaled: bool,
}

/// GPU-free reference implementation of the Vulkan 1.0 object state machine.
///
/// It models instance/physical-device/device/queue creation, memory allocation
/// with heap accounting, host mapping and staging copies, command pool and
/// command buffer recording states, pipeline barriers, descriptor set layouts,
/// pools, sets and updates, samplers, fences and semaphores, and queue
/// submission lifecycles. Validation failures are returned as [`VkFailure`]
/// with code [`VK_ERROR_VALIDATION_FAILED_EXT`].
pub struct SoftwareVulkan {
    next_handle: u64,
    pub device_info: PhysicalDeviceInfo,
    pub queue_families: Vec<QueueFamilyInfo>,
    pub memory_properties: MemoryProperties,
    instances: HashMap<u64, SoftInstance>,
    phys_devs: HashMap<u64, SoftPhysDev>,
    devices: HashMap<u64, SoftDevice>,
    queues: HashMap<u64, SoftQueue>,
    buffers: HashMap<u64, SoftBuffer>,
    images: HashMap<u64, SoftImage>,
    image_views: HashMap<u64, SoftImageView>,
    memories: HashMap<u64, SoftMemory>,
    command_pools: HashMap<u64, SoftCommandPool>,
    command_buffers: HashMap<u64, SoftCommandBuffer>,
    descriptor_layouts: HashMap<u64, Vec<DescriptorBinding>>,
    descriptor_pools: HashMap<u64, SoftDescriptorPool>,
    descriptor_sets: HashMap<u64, SoftDescriptorSet>,
    samplers: HashMap<u64, (u64, SamplerDesc)>,
    fences: HashMap<u64, SoftFence>,
    semaphores: HashMap<u64, SoftSemaphore>,
    pub submit_count: u64,
    pub barrier_count: u64,
}

impl Default for SoftwareVulkan {
    fn default() -> Self {
        Self::new()
    }
}

impl SoftwareVulkan {
    pub fn new() -> Self {
        let device_info = PhysicalDeviceInfo {
            api_version: VK_API_VERSION_1_0,
            driver_version: 1,
            vendor_id: 0x4D38_534F,
            device_id: 0x0001,
            device_type: 4,
            device_name: "minidex-soft-vulkan".to_string(),
            pipeline_cache_uuid: [0x4D, 0x38, 0x53, 0x4F, 0x46, 0x54, 0x56, 0x4B, 0, 0, 0, 0, 0, 0, 0, 1],
            limits: software_device_limits(),
        };
        let queue_families = vec![QueueFamilyInfo {
            index: 0,
            queue_flags: VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT | VK_QUEUE_TRANSFER_BIT,
            queue_count: 2,
            timestamp_valid_bits: 64,
            min_image_transfer_granularity: [1, 1, 1],
        }];
        let memory_properties = MemoryProperties {
            memory_types: vec![
                MemoryType {
                    property_flags: VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
                    heap_index: 0,
                },
                MemoryType {
                    property_flags: VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                    heap_index: 1,
                },
                MemoryType {
                    property_flags: VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_CACHED_BIT,
                    heap_index: 1,
                },
            ],
            memory_heaps: vec![
                MemoryHeap { size: 128 * 1024 * 1024, flags: VK_MEMORY_HEAP_DEVICE_LOCAL_BIT },
                MemoryHeap { size: 64 * 1024 * 1024, flags: 0 },
            ],
        };
        Self {
            next_handle: 0x1_0000,
            device_info,
            queue_families,
            memory_properties,
            instances: HashMap::new(),
            phys_devs: HashMap::new(),
            devices: HashMap::new(),
            queues: HashMap::new(),
            buffers: HashMap::new(),
            images: HashMap::new(),
            image_views: HashMap::new(),
            memories: HashMap::new(),
            command_pools: HashMap::new(),
            command_buffers: HashMap::new(),
            descriptor_layouts: HashMap::new(),
            descriptor_pools: HashMap::new(),
            descriptor_sets: HashMap::new(),
            samplers: HashMap::new(),
            fences: HashMap::new(),
            semaphores: HashMap::new(),
            submit_count: 0,
            barrier_count: 0,
        }
    }

    fn alloc_handle(&mut self) -> u64 {
        let h = self.next_handle;
        self.next_handle += 1;
        h
    }

    fn check_device(&self, dev: u64, op: &'static str) -> VkResult<()> {
        if self.devices.contains_key(&dev) {
            Ok(())
        } else {
            Err(VkFailure::validation(op, format!("unknown VkDevice handle {dev:#x}")))
        }
    }

    fn check_device_queue(&self, dev: u64, queue: u64, op: &'static str) -> VkResult<&SoftQueue> {
        self.check_device(dev, op)?;
        let q = self
            .queues
            .get(&queue)
            .ok_or_else(|| VkFailure::validation(op, format!("unknown VkQueue handle {queue:#x}")))?;
        if q.dev != dev {
            return Err(VkFailure::validation(op, format!("VkQueue {queue:#x} does not belong to device {dev:#x}")));
        }
        Ok(q)
    }

    // ---- instance / physical device / device ----

    pub fn create_instance(&mut self, app_name: &str, api_version: u32) -> VkResult<u64> {
        let api = if api_version == 0 { VK_API_VERSION_1_0 } else { api_version };
        if api_version_major(api) != 1 {
            return Err(VkFailure::new(
                "vkCreateInstance",
                VK_ERROR_INCOMPATIBLE_DRIVER,
                format!("unsupported apiVersion {}.{}", api_version_major(api), api_version_minor(api)),
            ));
        }
        let h = self.alloc_handle();
        self.instances.insert(h, SoftInstance { api_version: api, app_name: app_name.to_string() });
        Ok(h)
    }

    pub fn destroy_instance(&mut self, instance: u64) -> VkResult<()> {
        if self.instances.remove(&instance).is_none() {
            return Err(VkFailure::validation("vkDestroyInstance", format!("unknown VkInstance handle {instance:#x}")));
        }
        self.phys_devs.retain(|_, p| p.instance != instance);
        Ok(())
    }

    pub fn enumerate_physical_devices(&mut self, instance: u64) -> VkResult<Vec<u64>> {
        if !self.instances.contains_key(&instance) {
            return Err(VkFailure::validation(
                "vkEnumeratePhysicalDevices",
                format!("unknown VkInstance handle {instance:#x}"),
            ));
        }
        if let Some((&h, _)) = self.phys_devs.iter().find(|(_, p)| p.instance == instance) {
            return Ok(vec![h]);
        }
        let h = self.alloc_handle();
        self.phys_devs.insert(h, SoftPhysDev { instance });
        Ok(vec![h])
    }

    pub fn physical_device_info(&self, phys: u64) -> VkResult<PhysicalDeviceInfo> {
        if !self.phys_devs.contains_key(&phys) {
            return Err(VkFailure::validation(
                "vkGetPhysicalDeviceProperties",
                format!("unknown VkPhysicalDevice handle {phys:#x}"),
            ));
        }
        Ok(self.device_info.clone())
    }

    pub fn queue_family_info(&self, phys: u64) -> VkResult<Vec<QueueFamilyInfo>> {
        if !self.phys_devs.contains_key(&phys) {
            return Err(VkFailure::validation(
                "vkGetPhysicalDeviceQueueFamilyProperties",
                format!("unknown VkPhysicalDevice handle {phys:#x}"),
            ));
        }
        Ok(self.queue_families.clone())
    }

    pub fn memory_properties(&self, phys: u64) -> VkResult<MemoryProperties> {
        if !self.phys_devs.contains_key(&phys) {
            return Err(VkFailure::validation(
                "vkGetPhysicalDeviceMemoryProperties",
                format!("unknown VkPhysicalDevice handle {phys:#x}"),
            ));
        }
        Ok(self.memory_properties.clone())
    }

    pub fn create_device(&mut self, phys: u64, queue_families: &[u32]) -> VkResult<u64> {
        if !self.phys_devs.contains_key(&phys) {
            return Err(VkFailure::validation("vkCreateDevice", format!("unknown VkPhysicalDevice handle {phys:#x}")));
        }
        if queue_families.is_empty() {
            return Err(VkFailure::validation("vkCreateDevice", "at least one queue family must be requested"));
        }
        let mut seen = HashSet::new();
        for &fi in queue_families {
            let Some(qf) = self.queue_families.get(fi as usize) else {
                return Err(VkFailure::validation("vkCreateDevice", format!("unknown queue family index {fi}")));
            };
            if qf.queue_count == 0 {
                return Err(VkFailure::validation("vkCreateDevice", format!("queue family {fi} has no queues")));
            }
            if !seen.insert(fi) {
                return Err(VkFailure::validation("vkCreateDevice", format!("queue family {fi} requested more than once")));
            }
        }
        let heaps = self.memory_properties.memory_heaps.len();
        let h = self.alloc_handle();
        self.devices.insert(h, SoftDevice { phys, families: queue_families.to_vec(), heap_used: vec![0; heaps] });
        Ok(h)
    }

    fn purge_device(&mut self, dev: u64) {
        self.queues.retain(|_, q| q.dev != dev);
        self.buffers.retain(|_, b| b.dev != dev);
        self.images.retain(|_, i| i.dev != dev);
        self.image_views.retain(|_, v| v.dev != dev);
        self.memories.retain(|_, m| m.dev != dev);
        self.command_pools.retain(|_, p| p.dev != dev);
        self.command_buffers.retain(|_, cb| cb.dev != dev);
        self.descriptor_layouts.retain(|_, _| true);
        self.descriptor_pools.retain(|_, p| p.dev != dev);
        self.descriptor_sets.retain(|_, s| s.dev != dev);
        self.samplers.retain(|_, (d, _)| *d != dev);
        self.fences.retain(|_, f| f.dev != dev);
        self.semaphores.retain(|_, s| s.dev != dev);
    }

    pub fn destroy_device(&mut self, dev: u64) -> VkResult<()> {
        if self.devices.remove(&dev).is_none() {
            return Err(VkFailure::validation("vkDestroyDevice", format!("unknown VkDevice handle {dev:#x}")));
        }
        self.purge_device(dev);
        Ok(())
    }

    pub fn get_device_queue(&mut self, dev: u64, family: u32, index: u32) -> VkResult<u64> {
        self.check_device(dev, "vkGetDeviceQueue")?;
        let device = &self.devices[&dev];
        if !device.families.contains(&family) {
            return Err(VkFailure::validation(
                "vkGetDeviceQueue",
                format!("queue family {family} was not requested when the device was created"),
            ));
        }
        let qf = self
            .queue_families
            .get(family as usize)
            .ok_or_else(|| VkFailure::validation("vkGetDeviceQueue", format!("unknown queue family {family}")))?;
        if index >= qf.queue_count {
            return Err(VkFailure::validation(
                "vkGetDeviceQueue",
                format!("queue index {index} is out of range (queueCount {})", qf.queue_count),
            ));
        }
        if let Some((&h, _)) = self.queues.iter().find(|(_, q)| q.dev == dev && q.family == family && q.index == index) {
            return Ok(h);
        }
        let h = self.alloc_handle();
        self.queues.insert(h, SoftQueue { dev, family, index });
        Ok(h)
    }

    // ---- buffers / images / image views ----

    pub fn create_buffer(&mut self, dev: u64, size: u64, usage: u32) -> VkResult<u64> {
        self.check_device(dev, "vkCreateBuffer")?;
        if size == 0 {
            return Err(VkFailure::validation("vkCreateBuffer", "size must be greater than zero"));
        }
        if usage == 0 || usage & !VK_BUFFER_USAGE_FLAG_BITS_ALL != 0 {
            return Err(VkFailure::validation("vkCreateBuffer", format!("invalid usage flags {usage:#x}")));
        }
        let h = self.alloc_handle();
        self.buffers.insert(h, SoftBuffer { dev, size, usage, memory: None });
        Ok(h)
    }

    pub fn destroy_buffer(&mut self, dev: u64, buffer: u64) -> VkResult<()> {
        self.check_device(dev, "vkDestroyBuffer")?;
        match self.buffers.get(&buffer) {
            Some(b) if b.dev == dev => {
                self.buffers.remove(&buffer);
                Ok(())
            }
            Some(_) => Err(VkFailure::validation(
                "vkDestroyBuffer",
                format!("VkBuffer {buffer:#x} does not belong to device {dev:#x}"),
            )),
            None => Ok(()),
        }
    }

    pub fn buffer_memory_requirements(&self, dev: u64, buffer: u64) -> VkResult<MemoryRequirements> {
        let b = self
            .buffers
            .get(&buffer)
            .filter(|b| b.dev == dev)
            .ok_or_else(|| VkFailure::validation("vkGetBufferMemoryRequirements", format!("unknown VkBuffer handle {buffer:#x}")))?;
        Ok(MemoryRequirements { size: b.size, alignment: 16, memory_type_bits: self.all_memory_type_bits() })
    }

    fn all_memory_type_bits(&self) -> u32 {
        let n = self.memory_properties.memory_types.len().min(32);
        if n == 32 { u32::MAX } else { (1u32 << n) - 1 }
    }

    pub fn create_image(&mut self, dev: u64, desc: &ImageDesc) -> VkResult<u64> {
        self.check_device(dev, "vkCreateImage")?;
        validate_image_desc(desc)
            .map_err(|e| VkFailure::validation("vkCreateImage", format!("{e:#}")))?;
        let h = self.alloc_handle();
        self.images.insert(
            h,
            SoftImage { dev, desc: *desc, memory: None, layout: desc.initial_layout },
        );
        Ok(h)
    }

    pub fn destroy_image(&mut self, dev: u64, image: u64) -> VkResult<()> {
        self.check_device(dev, "vkDestroyImage")?;
        match self.images.get(&image) {
            Some(i) if i.dev == dev => {
                if self.image_views.values().any(|v| v.image == image) {
                    return Err(VkFailure::validation(
                        "vkDestroyImage",
                        format!("VkImage {image:#x} is still referenced by an image view"),
                    ));
                }
                self.images.remove(&image);
                Ok(())
            }
            Some(_) => Err(VkFailure::validation(
                "vkDestroyImage",
                format!("VkImage {image:#x} does not belong to device {dev:#x}"),
            )),
            None => Ok(()),
        }
    }

    pub fn image_memory_requirements(&self, dev: u64, image: u64) -> VkResult<MemoryRequirements> {
        let i = self
            .images
            .get(&image)
            .filter(|i| i.dev == dev)
            .ok_or_else(|| VkFailure::validation("vkGetImageMemoryRequirements", format!("unknown VkImage handle {image:#x}")))?;
        let block = format_block_size(i.desc.format)
            .ok_or_else(|| VkFailure::validation("vkGetImageMemoryRequirements", "unsupported image format"))?;
        let bytes = packed_image_bytes(i.desc.width, i.desc.height, block)
            .map_err(|e| VkFailure::validation("vkGetImageMemoryRequirements", format!("{e:#}")))?;
        Ok(MemoryRequirements { size: bytes.max(16), alignment: 16, memory_type_bits: self.all_memory_type_bits() })
    }

    pub fn image_layout(&self, image: u64) -> Option<u32> {
        self.images.get(&image).map(|i| i.layout)
    }

    pub fn create_image_view(&mut self, dev: u64, image: u64, format: u32, aspect_mask: u32) -> VkResult<u64> {
        self.check_device(dev, "vkCreateImageView")?;
        let img = self
            .images
            .get(&image)
            .filter(|i| i.dev == dev)
            .ok_or_else(|| VkFailure::validation("vkCreateImageView", format!("unknown VkImage handle {image:#x}")))?;
        if format_block_size(format).is_none() {
            return Err(VkFailure::validation("vkCreateImageView", format!("unsupported format {format}")));
        }
        if aspect_mask == 0 || aspect_mask & !VK_IMAGE_ASPECT_FLAG_BITS_ALL != 0 {
            return Err(VkFailure::validation("vkCreateImageView", format!("invalid aspect mask {aspect_mask:#x}")));
        }
        let _ = img;
        let h = self.alloc_handle();
        self.image_views.insert(h, SoftImageView { dev, image, format, aspect_mask });
        Ok(h)
    }

    pub fn destroy_image_view(&mut self, dev: u64, view: u64) -> VkResult<()> {
        self.check_device(dev, "vkDestroyImageView")?;
        match self.image_views.get(&view) {
            Some(v) if v.dev == dev => {
                self.image_views.remove(&view);
                Ok(())
            }
            Some(_) => Err(VkFailure::validation(
                "vkDestroyImageView",
                format!("VkImageView {view:#x} does not belong to device {dev:#x}"),
            )),
            None => Ok(()),
        }
    }

    // ---- memory ----

    pub fn allocate_memory(&mut self, dev: u64, size: u64, memory_type_index: u32) -> VkResult<u64> {
        self.check_device(dev, "vkAllocateMemory")?;
        if size == 0 {
            return Err(VkFailure::validation("vkAllocateMemory", "allocationSize must be greater than zero"));
        }
        let ty = self
            .memory_properties
            .memory_types
            .get(memory_type_index as usize)
            .copied()
            .ok_or_else(|| VkFailure::validation("vkAllocateMemory", format!("unknown memory type {memory_type_index}")))?;
        let heap_size = self
            .memory_properties
            .memory_heaps
            .get(ty.heap_index as usize)
            .map(|h| h.size)
            .ok_or_else(|| VkFailure::validation("vkAllocateMemory", format!("unknown heap {}", ty.heap_index)))?;
        let host_visible = ty.property_flags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT != 0;
        let data = if host_visible { Some(vec![0u8; size as usize]) } else { None };
        let device = self.devices.get_mut(&dev).expect("checked device");
        let used = device
            .heap_used
            .get_mut(ty.heap_index as usize)
            .ok_or_else(|| VkFailure::validation("vkAllocateMemory", format!("unknown heap {}", ty.heap_index)))?;
        if used.checked_add(size).map_or(true, |n| n > heap_size) {
            return Err(VkFailure::new(
                "vkAllocateMemory",
                VK_ERROR_OUT_OF_DEVICE_MEMORY,
                format!("heap {} has {} bytes free, requested {size}", ty.heap_index, heap_size.saturating_sub(*used)),
            ));
        }
        *used += size;
        let h = self.alloc_handle();
        self.memories.insert(
            h,
            SoftMemory {
                dev,
                size,
                type_index: memory_type_index,
                property_flags: ty.property_flags,
                heap_index: ty.heap_index,
                mapped: None,
                data,
            },
        );
        Ok(h)
    }

    pub fn allocate_memory_for(
        &mut self,
        dev: u64,
        requirements: MemoryRequirements,
        required_flags: u32,
    ) -> VkResult<u64> {
        let type_index = self
            .memory_properties
            .find_memory_type(requirements.memory_type_bits, required_flags)
            .ok_or_else(|| {
                VkFailure::validation(
                    "vkAllocateMemory",
                    format!("no memory type matches bits {:#x} with flags {required_flags:#x}", requirements.memory_type_bits),
                )
            })?;
        self.allocate_memory(dev, requirements.size, type_index)
    }

    pub fn free_memory(&mut self, dev: u64, memory: u64) -> VkResult<()> {
        self.check_device(dev, "vkFreeMemory")?;
        let Some(m) = self.memories.get(&memory) else {
            return Err(VkFailure::validation("vkFreeMemory", format!("unknown VkDeviceMemory handle {memory:#x}")));
        };
        if m.dev != dev {
            return Err(VkFailure::validation("vkFreeMemory", format!("memory {memory:#x} belongs to another device")));
        }
        if m.mapped.is_some() {
            return Err(VkFailure::validation("vkFreeMemory", format!("memory {memory:#x} is still mapped")));
        }
        if self.buffers.values().any(|b| b.memory.map(|(m, _)| m) == Some(memory))
            || self.images.values().any(|i| i.memory.map(|(m, _)| m) == Some(memory))
        {
            return Err(VkFailure::validation(
                "vkFreeMemory",
                format!("memory {memory:#x} is still bound to a buffer or image"),
            ));
        }
        let m = self.memories.remove(&memory).expect("checked memory");
        if let Some(device) = self.devices.get_mut(&dev) {
            if let Some(used) = device.heap_used.get_mut(m.heap_index as usize) {
                *used = used.saturating_sub(m.size);
            }
        }
        Ok(())
    }

    pub fn memory_heap_usage(&self, dev: u64, heap_index: u32) -> Option<u64> {
        self.devices.get(&dev).and_then(|d| d.heap_used.get(heap_index as usize).copied())
    }

    pub fn is_mapped(&self, memory: u64) -> bool {
        self.memories.get(&memory).map(|m| m.mapped.is_some()).unwrap_or(false)
    }

    pub fn bind_buffer_memory(&mut self, dev: u64, buffer: u64, memory: u64, offset: u64) -> VkResult<()> {
        self.check_device(dev, "vkBindBufferMemory")?;
        let reqs = {
            let b = self
                .buffers
                .get(&buffer)
                .filter(|b| b.dev == dev)
                .ok_or_else(|| VkFailure::validation("vkBindBufferMemory", format!("unknown VkBuffer handle {buffer:#x}")))?;
            if b.memory.is_some() {
                return Err(VkFailure::validation("vkBindBufferMemory", format!("VkBuffer {buffer:#x} already has memory bound")));
            }
            MemoryRequirements { size: b.size, alignment: 16, memory_type_bits: self.all_memory_type_bits() }
        };
        self.bind_memory_common(dev, memory, offset, reqs, "vkBindBufferMemory")?;
        if let Some(b) = self.buffers.get_mut(&buffer) {
            b.memory = Some((memory, offset));
        }
        Ok(())
    }

    pub fn bind_image_memory(&mut self, dev: u64, image: u64, memory: u64, offset: u64) -> VkResult<()> {
        self.check_device(dev, "vkBindImageMemory")?;
        let reqs = self.image_memory_requirements(dev, image)?;
        if self.images.get(&image).map(|i| i.memory.is_some()).unwrap_or(false) {
            return Err(VkFailure::validation("vkBindImageMemory", format!("VkImage {image:#x} already has memory bound")));
        }
        self.bind_memory_common(dev, memory, offset, reqs, "vkBindImageMemory")?;
        if let Some(i) = self.images.get_mut(&image) {
            i.memory = Some((memory, offset));
        }
        Ok(())
    }

    fn bind_memory_common(
        &self,
        dev: u64,
        memory: u64,
        offset: u64,
        reqs: MemoryRequirements,
        op: &'static str,
    ) -> VkResult<()> {
        let m = self
            .memories
            .get(&memory)
            .filter(|m| m.dev == dev)
            .ok_or_else(|| VkFailure::validation(op, format!("unknown VkDeviceMemory handle {memory:#x}")))?;
        validate_binding(reqs, memory, offset, m.size, m.type_index)
            .map_err(|e| VkFailure::validation(op, format!("{e:#}")))
    }

    pub fn map_memory(&mut self, dev: u64, memory: u64, offset: u64, size: u64) -> VkResult<u64> {
        self.check_device(dev, "vkMapMemory")?;
        let (alloc_size, property_flags, already) = {
            let m = self
                .memories
                .get(&memory)
                .filter(|m| m.dev == dev)
                .ok_or_else(|| VkFailure::validation("vkMapMemory", format!("unknown VkDeviceMemory handle {memory:#x}")))?;
            (m.size, m.property_flags, m.mapped.is_some())
        };
        if property_flags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT == 0 {
            return Err(VkFailure::validation("vkMapMemory", format!("memory {memory:#x} is not host-visible")));
        }
        if already {
            return Err(VkFailure::validation("vkMapMemory", format!("memory {memory:#x} is already mapped")));
        }
        let effective = validate_map_range(offset, size, alloc_size, "vkMapMemory")
            .map_err(|e| VkFailure::validation("vkMapMemory", format!("{e:#}")))?;
        if let Some(m) = self.memories.get_mut(&memory) {
            m.mapped = Some((offset, effective));
        }
        Ok(0x7F00_0000_0000_0000u64 | (memory & 0xFFFF_FFFF))
    }

    pub fn unmap_memory(&mut self, dev: u64, memory: u64) -> VkResult<()> {
        self.check_device(dev, "vkUnmapMemory")?;
        let m = self
            .memories
            .get_mut(&memory)
            .filter(|m| m.dev == dev)
            .ok_or_else(|| VkFailure::validation("vkUnmapMemory", format!("unknown VkDeviceMemory handle {memory:#x}")))?;
        if m.mapped.is_none() {
            return Err(VkFailure::validation("vkUnmapMemory", format!("memory {memory:#x} is not mapped")));
        }
        m.mapped = None;
        Ok(())
    }

    pub fn flush_mapped_memory_ranges(&mut self, dev: u64, ranges: &[MappedRange]) -> VkResult<()> {
        self.mapped_range_op(dev, ranges, "vkFlushMappedMemoryRanges")
    }

    pub fn invalidate_mapped_memory_ranges(&mut self, dev: u64, ranges: &[MappedRange]) -> VkResult<()> {
        self.mapped_range_op(dev, ranges, "vkInvalidateMappedMemoryRanges")
    }

    fn mapped_range_op(&self, dev: u64, ranges: &[MappedRange], op: &'static str) -> VkResult<()> {
        self.check_device(dev, op)?;
        for r in ranges {
            let m = self
                .memories
                .get(&r.memory)
                .filter(|m| m.dev == dev)
                .ok_or_else(|| VkFailure::validation(op, format!("unknown VkDeviceMemory handle {:#x}", r.memory)))?;
            if m.property_flags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT == 0 {
                return Err(VkFailure::validation(op, format!("memory {:#x} is not host-visible", r.memory)));
            }
            validate_mapped_range(r, m.size, m.mapped, op)
                .map_err(|e| VkFailure::validation(op, format!("{e:#}")))?;
        }
        Ok(())
    }

    fn buffer_binding(&self, dev: u64, buffer: u64, op: &'static str) -> VkResult<(u64, u64, u64)> {
        let b = self
            .buffers
            .get(&buffer)
            .filter(|b| b.dev == dev)
            .ok_or_else(|| VkFailure::validation(op, format!("unknown VkBuffer handle {buffer:#x}")))?;
        let (memory, mem_offset) = b
            .memory
            .ok_or_else(|| VkFailure::validation(op, format!("VkBuffer {buffer:#x} has no memory bound")))?;
        Ok((memory, mem_offset, b.size))
    }

    fn write_host_bytes(&mut self, dev: u64, memory: u64, abs_offset: u64, data: &[u8], op: &'static str) -> VkResult<()> {
        let m = self
            .memories
            .get_mut(&memory)
            .filter(|m| m.dev == dev)
            .ok_or_else(|| VkFailure::validation(op, format!("unknown VkDeviceMemory handle {memory:#x}")))?;
        if m.property_flags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT == 0 {
            return Err(VkFailure::validation(op, format!("memory {memory:#x} is not host-visible")));
        }
        let (map_off, map_size) = m
            .mapped
            .ok_or_else(|| VkFailure::validation(op, format!("memory {memory:#x} is not mapped")))?;
        let end = abs_offset
            .checked_add(data.len() as u64)
            .ok_or_else(|| VkFailure::validation(op, "range overflow"))?;
        if abs_offset < map_off || end > map_off + map_size || end > m.size {
            return Err(VkFailure::validation(
                op,
                format!("range {abs_offset:#x}..{end:#x} is outside the mapped range {map_off:#x}..{:#x}", map_off + map_size),
            ));
        }
        let buf = m.data.as_mut().ok_or_else(|| VkFailure::validation(op, "mapped memory has no host storage"))?;
        buf[abs_offset as usize..end as usize].copy_from_slice(data);
        Ok(())
    }

    fn read_host_bytes(&self, dev: u64, memory: u64, abs_offset: u64, len: usize, op: &'static str) -> VkResult<Vec<u8>> {
        let m = self
            .memories
            .get(&memory)
            .filter(|m| m.dev == dev)
            .ok_or_else(|| VkFailure::validation(op, format!("unknown VkDeviceMemory handle {memory:#x}")))?;
        if m.property_flags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT == 0 {
            return Err(VkFailure::validation(op, format!("memory {memory:#x} is not host-visible")));
        }
        let (map_off, map_size) = m
            .mapped
            .ok_or_else(|| VkFailure::validation(op, format!("memory {memory:#x} is not mapped")))?;
        let end = abs_offset
            .checked_add(len as u64)
            .ok_or_else(|| VkFailure::validation(op, "range overflow"))?;
        if abs_offset < map_off || end > map_off + map_size || end > m.size {
            return Err(VkFailure::validation(
                op,
                format!("range {abs_offset:#x}..{end:#x} is outside the mapped range {map_off:#x}..{:#x}", map_off + map_size),
            ));
        }
        let buf = m.data.as_ref().ok_or_else(|| VkFailure::validation(op, "mapped memory has no host storage"))?;
        Ok(buf[abs_offset as usize..end as usize].to_vec())
    }

    pub fn staging_upload_buffer(&mut self, dev: u64, buffer: u64, offset: u64, data: &[u8]) -> VkResult<()> {
        const OP: &str = "staging_upload_buffer";
        self.check_device(dev, OP)?;
        let (memory, mem_offset, buffer_size) = self.buffer_binding(dev, buffer, OP)?;
        let end = offset
            .checked_add(data.len() as u64)
            .ok_or_else(|| VkFailure::validation(OP, "offset overflow"))?;
        if end > buffer_size {
            return Err(VkFailure::validation(
                OP,
                format!("range {offset:#x}..{end:#x} exceeds buffer size {buffer_size:#x}"),
            ));
        }
        self.write_host_bytes(dev, memory, mem_offset + offset, data, OP)
    }

    pub fn staging_readback_buffer(&self, dev: u64, buffer: u64, offset: u64, len: usize) -> VkResult<Vec<u8>> {
        const OP: &str = "staging_readback_buffer";
        self.check_device(dev, OP)?;
        let (memory, mem_offset, buffer_size) = self.buffer_binding(dev, buffer, OP)?;
        let end = offset
            .checked_add(len as u64)
            .ok_or_else(|| VkFailure::validation(OP, "offset overflow"))?;
        if end > buffer_size {
            return Err(VkFailure::validation(
                OP,
                format!("range {offset:#x}..{end:#x} exceeds buffer size {buffer_size:#x}"),
            ));
        }
        self.read_host_bytes(dev, memory, mem_offset + offset, len, OP)
    }

    fn image_binding(&self, dev: u64, image: u64, op: &'static str) -> VkResult<(u64, u64, ImageDesc, u32)> {
        let i = self
            .images
            .get(&image)
            .filter(|i| i.dev == dev)
            .ok_or_else(|| VkFailure::validation(op, format!("unknown VkImage handle {image:#x}")))?;
        let (memory, mem_offset) = i
            .memory
            .ok_or_else(|| VkFailure::validation(op, format!("VkImage {image:#x} has no memory bound")))?;
        Ok((memory, mem_offset, i.desc, i.layout))
    }

    pub fn staging_upload_image(&mut self, dev: u64, image: u64, data: &[u8], row_pitch: u32) -> VkResult<()> {
        const OP: &str = "staging_upload_image";
        self.check_device(dev, OP)?;
        let (memory, mem_offset, desc, layout) = self.image_binding(dev, image, OP)?;
        if layout != VK_IMAGE_LAYOUT_GENERAL && layout != VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL {
            return Err(VkFailure::validation(
                OP,
                format!("image {image:#x} layout is {layout}, expected GENERAL or TRANSFER_DST_OPTIMAL"),
            ));
        }
        let block = format_block_size(desc.format)
            .ok_or_else(|| VkFailure::validation(OP, format!("unsupported image format {}", desc.format)))?;
        let row_bytes = desc
            .width
            .checked_mul(block)
            .ok_or_else(|| VkFailure::validation(OP, "image row overflow"))?;
        let pitch = if row_pitch == 0 { row_bytes } else { row_pitch };
        if pitch < row_bytes {
            return Err(VkFailure::validation(
                OP,
                format!("rowPitch {pitch} is smaller than the {row_bytes}-byte row"),
            ));
        }
        let packed = packed_image_bytes(desc.width, desc.height, block)
            .map_err(|e| VkFailure::validation(OP, format!("{e:#}")))? as usize;
        let need = (desc.height as u64 - 1) * pitch as u64 + row_bytes as u64;
        if (data.len() as u64) < need {
            return Err(VkFailure::validation(
                OP,
                format!("data has {} bytes but {need} are required", data.len()),
            ));
        }
        if pitch == row_bytes {
            return self.write_host_bytes(dev, memory, mem_offset, &data[..packed], OP);
        }
        let mut packed_data = Vec::with_capacity(packed);
        for row in 0..desc.height as usize {
            let start = row * pitch as usize;
            if start + row_bytes as usize > data.len() {
                return Err(VkFailure::validation(OP, "image data is shorter than height * rowPitch"));
            }
            packed_data.extend_from_slice(&data[start..start + row_bytes as usize]);
        }
        self.write_host_bytes(dev, memory, mem_offset, &packed_data, OP)
    }

    pub fn staging_readback_image(&self, dev: u64, image: u64) -> VkResult<Vec<u8>> {
        const OP: &str = "staging_readback_image";
        self.check_device(dev, OP)?;
        let (memory, mem_offset, desc, layout) = self.image_binding(dev, image, OP)?;
        if layout != VK_IMAGE_LAYOUT_GENERAL && layout != VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL {
            return Err(VkFailure::validation(
                OP,
                format!("image {image:#x} layout is {layout}, expected GENERAL or TRANSFER_SRC_OPTIMAL"),
            ));
        }
        let block = format_block_size(desc.format)
            .ok_or_else(|| VkFailure::validation(OP, format!("unsupported image format {}", desc.format)))?;
        let packed = packed_image_bytes(desc.width, desc.height, block)
            .map_err(|e| VkFailure::validation(OP, format!("{e:#}")))? as usize;
        self.read_host_bytes(dev, memory, mem_offset, packed, OP)
    }

    // ---- command pools and command buffers ----

    pub fn create_command_pool(&mut self, dev: u64, queue_family_index: u32, flags: u32) -> VkResult<u64> {
        self.check_device(dev, "vkCreateCommandPool")?;
        if flags & !VK_COMMAND_POOL_CREATE_FLAG_BITS_ALL != 0 {
            return Err(VkFailure::validation("vkCreateCommandPool", format!("invalid flags {flags:#x}")));
        }
        let device = &self.devices[&dev];
        let valid_family = device.families.contains(&queue_family_index)
            || (queue_family_index as usize) < self.queue_families.len();
        if !valid_family {
            return Err(VkFailure::validation(
                "vkCreateCommandPool",
                format!("unknown queue family index {queue_family_index}"),
            ));
        }
        let h = self.alloc_handle();
        self.command_pools.insert(h, SoftCommandPool { dev, family: queue_family_index, flags });
        Ok(h)
    }

    pub fn destroy_command_pool(&mut self, dev: u64, pool: u64) -> VkResult<()> {
        self.check_device(dev, "vkDestroyCommandPool")?;
        match self.command_pools.get(&pool) {
            Some(p) if p.dev == dev => {
                if self
                    .command_buffers
                    .values()
                    .any(|cb| cb.pool == pool && cb.state == CommandBufferState::Pending)
                {
                    return Err(VkFailure::validation(
                        "vkDestroyCommandPool",
                        format!("pool {pool:#x} still has pending command buffers"),
                    ));
                }
                self.command_pools.remove(&pool);
                self.command_buffers.retain(|_, cb| cb.pool != pool);
                Ok(())
            }
            Some(_) => Err(VkFailure::validation(
                "vkDestroyCommandPool",
                format!("VkCommandPool {pool:#x} does not belong to device {dev:#x}"),
            )),
            None => Ok(()),
        }
    }

    pub fn allocate_command_buffers(
        &mut self,
        dev: u64,
        pool: u64,
        level: u32,
        count: u32,
    ) -> VkResult<Vec<u64>> {
        const OP: &str = "vkAllocateCommandBuffers";
        self.check_device(dev, OP)?;
        {
            let p = self
                .command_pools
                .get(&pool)
                .filter(|p| p.dev == dev)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkCommandPool handle {pool:#x}")))?;
            let _ = p;
        }
        if level > VK_COMMAND_BUFFER_LEVEL_SECONDARY {
            return Err(VkFailure::validation(OP, format!("invalid level {level}")));
        }
        if count == 0 {
            return Err(VkFailure::validation(OP, "commandBufferCount must be greater than zero"));
        }
        if self
            .command_buffers
            .values()
            .any(|cb| cb.pool == pool && cb.state == CommandBufferState::Recording)
        {
            return Err(VkFailure::validation(OP, format!("pool {pool:#x} is in the recording state")));
        }
        let mut out = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let h = self.alloc_handle();
            self.command_buffers.insert(
                h,
                SoftCommandBuffer {
                    dev,
                    pool,
                    level,
                    state: CommandBufferState::Initial,
                    usage: 0,
                    barriers_recorded: 0,
                    pending_queue: None,
                    pending_fence: None,
                },
            );
            out.push(h);
        }
        Ok(out)
    }

    pub fn free_command_buffers(&mut self, dev: u64, pool: u64, buffers: &[u64]) -> VkResult<()> {
        const OP: &str = "vkFreeCommandBuffers";
        self.check_device(dev, OP)?;
        if !matches!(self.command_pools.get(&pool), Some(p) if p.dev == dev) {
            return Err(VkFailure::validation(OP, format!("unknown VkCommandPool handle {pool:#x}")));
        }
        for &b in buffers {
            let cb = self
                .command_buffers
                .get(&b)
                .filter(|cb| cb.dev == dev && cb.pool == pool)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkCommandBuffer handle {b:#x} for pool {pool:#x}")))?;
            if cb.state == CommandBufferState::Pending {
                return Err(VkFailure::validation(OP, format!("command buffer {b:#x} is still pending")));
            }
        }
        for &b in buffers {
            self.command_buffers.remove(&b);
        }
        Ok(())
    }

    pub fn command_buffer_state(&self, command_buffer: u64) -> Option<CommandBufferState> {
        self.command_buffers.get(&command_buffer).map(|cb| cb.state)
    }

    fn command_buffer_mut(&mut self, dev: u64, cb: u64, op: &'static str) -> VkResult<&mut SoftCommandBuffer> {
        self.command_buffers
            .get_mut(&cb)
            .filter(|c| c.dev == dev)
            .ok_or_else(|| VkFailure::validation(op, format!("unknown VkCommandBuffer handle {cb:#x}")))
    }

    pub fn reset_command_pool(&mut self, dev: u64, pool: u64, flags: u32) -> VkResult<()> {
        const OP: &str = "vkResetCommandPool";
        self.check_device(dev, OP)?;
        if !matches!(self.command_pools.get(&pool), Some(p) if p.dev == dev) {
            return Err(VkFailure::validation(OP, format!("unknown VkCommandPool handle {pool:#x}")));
        }
        if flags & !0x1 != 0 {
            return Err(VkFailure::validation(OP, format!("invalid flags {flags:#x}")));
        }
        if self
            .command_buffers
            .values()
            .any(|cb| cb.pool == pool && cb.state == CommandBufferState::Pending)
        {
            return Err(VkFailure::validation(OP, format!("pool {pool:#x} still has pending command buffers")));
        }
        for cb in self.command_buffers.values_mut() {
            if cb.pool == pool {
                cb.state = CommandBufferState::Initial;
                cb.usage = 0;
            }
        }
        Ok(())
    }

    pub fn reset_command_buffer(&mut self, dev: u64, command_buffer: u64) -> VkResult<()> {
        const OP: &str = "vkResetCommandBuffer";
        self.check_device(dev, OP)?;
        let (pool, state) = {
            let cb = self
                .command_buffers
                .get(&command_buffer)
                .filter(|c| c.dev == dev)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkCommandBuffer handle {command_buffer:#x}")))?;
            (cb.pool, cb.state)
        };
        if state == CommandBufferState::Pending {
            return Err(VkFailure::validation(OP, format!("command buffer {command_buffer:#x} is still pending")));
        }
        let pool_flags = self
            .command_pools
            .get(&pool)
            .map(|p| p.flags)
            .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkCommandPool handle {pool:#x}")))?;
        if pool_flags & VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT == 0 {
            return Err(VkFailure::validation(
                OP,
                format!("pool {pool:#x} was created without VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT"),
            ));
        }
        let cb = self.command_buffer_mut(dev, command_buffer, OP)?;
        cb.state = CommandBufferState::Initial;
        cb.usage = 0;
        Ok(())
    }

    pub fn begin_command_buffer(&mut self, dev: u64, command_buffer: u64, usage: u32) -> VkResult<()> {
        const OP: &str = "vkBeginCommandBuffer";
        self.check_device(dev, OP)?;
        let (pool, state) = {
            let cb = self.command_buffers.get(&command_buffer).filter(|c| c.dev == dev)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkCommandBuffer handle {command_buffer:#x}")))?;
            (cb.pool, cb.state)
        };
        if state != CommandBufferState::Initial {
            return Err(VkFailure::validation(
                OP,
                format!("command buffer {command_buffer:#x} is in state {state:?}, expected Initial"),
            ));
        }
        if usage & !VK_COMMAND_BUFFER_USAGE_FLAG_BITS_ALL != 0 {
            return Err(VkFailure::validation(OP, format!("invalid usage flags {usage:#x}")));
        }
        if self
            .command_buffers
            .values()
            .any(|cb| cb.pool == pool && cb.state == CommandBufferState::Recording)
        {
            return Err(VkFailure::validation(OP, format!("pool {pool:#x} already has a recording command buffer")));
        }
        let cb = self.command_buffer_mut(dev, command_buffer, OP)?;
        cb.state = CommandBufferState::Recording;
        cb.usage = usage;
        cb.barriers_recorded = 0;
        Ok(())
    }

    pub fn end_command_buffer(&mut self, dev: u64, command_buffer: u64) -> VkResult<()> {
        const OP: &str = "vkEndCommandBuffer";
        self.check_device(dev, OP)?;
        let cb = self.command_buffer_mut(dev, command_buffer, OP)?;
        if cb.state != CommandBufferState::Recording {
            return Err(VkFailure::validation(
                OP,
                format!("command buffer {command_buffer:#x} is in state {:?}, expected Recording", cb.state),
            ));
        }
        cb.state = CommandBufferState::Executable;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn cmd_pipeline_barrier(
        &mut self,
        dev: u64,
        command_buffer: u64,
        src_stage_mask: u32,
        dst_stage_mask: u32,
        dependency_flags: u32,
        memory_barriers: &[MemoryBarrier],
        buffer_barriers: &[BufferBarrier],
        image_barriers: &[ImageBarrier],
    ) -> VkResult<()> {
        const OP: &str = "vkCmdPipelineBarrier";
        self.check_device(dev, OP)?;
        let recording = self
            .command_buffers
            .get(&command_buffer)
            .filter(|c| c.dev == dev)
            .map(|c| c.state)
            .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkCommandBuffer handle {command_buffer:#x}")))?;
        if recording != CommandBufferState::Recording {
            return Err(VkFailure::validation(OP, format!("command buffer {command_buffer:#x} is not recording")));
        }
        validate_barrier_flags(src_stage_mask, dst_stage_mask, dependency_flags)
            .map_err(|e| VkFailure::validation(OP, format!("{e:#}")))?;
        for m in memory_barriers {
            validate_access_mask(m.src_access_mask, "srcAccessMask")
                .and_then(|_| validate_access_mask(m.dst_access_mask, "dstAccessMask"))
                .map_err(|e| VkFailure::validation(OP, format!("{e:#}")))?;
        }
        for b in buffer_barriers {
            let size = self
                .buffers
                .get(&b.buffer)
                .filter(|x| x.dev == dev)
                .map(|x| x.size)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkBuffer handle {:#x}", b.buffer)))?;
            validate_buffer_barrier(b, size).map_err(|e| VkFailure::validation(OP, format!("{e:#}")))?;
        }
        let mut new_layouts: Vec<(u64, u32)> = Vec::with_capacity(image_barriers.len());
        for im in image_barriers {
            let img = self
                .images
                .get(&im.image)
                .filter(|x| x.dev == dev)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkImage handle {:#x}", im.image)))?;
            validate_image_barrier(im).map_err(|e| VkFailure::validation(OP, format!("{e:#}")))?;
            if im.base_mip_level >= 1 || im.level_count > 1 || im.base_array_layer >= 1 || im.layer_count > 1 {
                return Err(VkFailure::validation(
                    OP,
                    format!(
                        "image barrier subresource range (mip {}..+{}, layer {}..+{}) exceeds the 1x1 subresource of image {:#x}",
                        im.base_mip_level, im.level_count, im.base_array_layer, im.layer_count, im.image
                    ),
                ));
            }
            let _ = img;
            new_layouts.push((im.image, im.new_layout));
        }
        for (image, layout) in new_layouts {
            if let Some(img) = self.images.get_mut(&image) {
                img.layout = layout;
            }
        }
        if let Some(cb) = self.command_buffers.get_mut(&command_buffer) {
            cb.barriers_recorded += 1;
        }
        self.barrier_count += 1;
        Ok(())
    }

    // ---- descriptor set layouts, pools, sets ----

    pub fn create_descriptor_set_layout(&mut self, dev: u64, bindings: &[DescriptorBinding]) -> VkResult<u64> {
        self.check_device(dev, "vkCreateDescriptorSetLayout")?;
        validate_descriptor_bindings(bindings)
            .map_err(|e| VkFailure::validation("vkCreateDescriptorSetLayout", e))?;
        if self.descriptor_layouts.len() >= self.device_info.limits.max_bound_descriptor_sets as usize * 16 {
            return Err(VkFailure::validation("vkCreateDescriptorSetLayout", "too many descriptor set layouts"));
        }
        let h = self.alloc_handle();
        self.descriptor_layouts.insert(h, bindings.to_vec());
        Ok(h)
    }

    pub fn destroy_descriptor_set_layout(&mut self, dev: u64, layout: u64) -> VkResult<()> {
        const OP: &str = "vkDestroyDescriptorSetLayout";
        self.check_device(dev, OP)?;
        if !self.descriptor_layouts.contains_key(&layout) {
            return Ok(());
        }
        if self.descriptor_sets.values().any(|s| s.dev == dev && s.layout == layout) {
            return Err(VkFailure::validation(
                OP,
                format!("descriptor set layout {layout:#x} is still in use by a descriptor set"),
            ));
        }
        self.descriptor_layouts.remove(&layout);
        Ok(())
    }

    pub fn create_descriptor_pool(
        &mut self,
        dev: u64,
        sizes: &[(u32, u32)],
        max_sets: u32,
        flags: u32,
    ) -> VkResult<u64> {
        const OP: &str = "vkCreateDescriptorPool";
        self.check_device(dev, OP)?;
        if flags & !VK_DESCRIPTOR_POOL_CREATE_FLAG_BITS_ALL != 0 {
            return Err(VkFailure::validation(OP, format!("invalid flags {flags:#x}")));
        }
        if max_sets == 0 {
            return Err(VkFailure::validation(OP, "maxSets must be greater than zero"));
        }
        let mut remaining: HashMap<u32, u32> = HashMap::new();
        for &(ty, count) in sizes {
            if ty > VK_DESCRIPTOR_TYPE_MAX {
                return Err(VkFailure::validation(OP, format!("invalid descriptor type {ty}")));
            }
            if count == 0 {
                return Err(VkFailure::validation(OP, "descriptor pool size counts must be greater than zero"));
            }
            *remaining.entry(ty).or_insert(0) += count;
        }
        let h = self.alloc_handle();
        self.descriptor_pools.insert(
            h,
            SoftDescriptorPool { dev, flags, max_sets, remaining, sets: Vec::new() },
        );
        Ok(h)
    }

    pub fn destroy_descriptor_pool(&mut self, dev: u64, pool: u64) -> VkResult<()> {
        const OP: &str = "vkDestroyDescriptorPool";
        self.check_device(dev, OP)?;
        match self.descriptor_pools.get(&pool) {
            Some(p) if p.dev == dev => {
                self.descriptor_pools.remove(&pool);
                self.descriptor_sets.retain(|_, s| s.pool != pool);
                Ok(())
            }
            Some(_) => Err(VkFailure::validation(OP, format!("VkDescriptorPool {pool:#x} belongs to another device"))),
            None => Ok(()),
        }
    }

    pub fn allocate_descriptor_sets(
        &mut self,
        dev: u64,
        pool: u64,
        layout: u64,
        count: u32,
    ) -> VkResult<Vec<u64>> {
        const OP: &str = "vkAllocateDescriptorSets";
        self.check_device(dev, OP)?;
        if count == 0 {
            return Err(VkFailure::validation(OP, "descriptorSetCount must be greater than zero"));
        }
        let bindings = self
            .descriptor_layouts
            .get(&layout)
            .cloned()
            .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkDescriptorSetLayout handle {layout:#x}")))?;
        {
            let p = self
                .descriptor_pools
                .get(&pool)
                .filter(|p| p.dev == dev)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkDescriptorPool handle {pool:#x}")))?;
            if p.sets.len() as u32 + count > p.max_sets {
                return Err(VkFailure::new(
                    OP,
                    VK_ERROR_OUT_OF_POOL_MEMORY,
                    format!("pool {pool:#x} would exceed maxSets {}", p.max_sets),
                ));
            }
        }
        let mut needed: HashMap<u32, u32> = HashMap::new();
        for b in &bindings {
            *needed.entry(b.descriptor_type).or_insert(0) += b.descriptor_count * count;
        }
        {
            let p = self.descriptor_pools.get(&pool).expect("checked pool");
            for (ty, need) in &needed {
                let have = p.remaining.get(ty).copied().unwrap_or(0);
                if have < *need {
                    return Err(VkFailure::new(
                        OP,
                        VK_ERROR_OUT_OF_POOL_MEMORY,
                        format!("pool {pool:#x} has {have} descriptors of type {ty}, {need} required"),
                    ));
                }
            }
        }
        let p = self.descriptor_pools.get_mut(&pool).expect("checked pool");
        for (ty, need) in needed {
            *p.remaining.get_mut(&ty).expect("checked remaining") -= need;
        }
        let mut out = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let h = self.alloc_handle();
            self.descriptor_sets.insert(
                h,
                SoftDescriptorSet {
                    dev,
                    pool,
                    layout,
                    bindings: bindings.clone(),
                    writes: HashMap::new(),
                },
            );
            self.descriptor_pools.get_mut(&pool).expect("checked pool").sets.push(h);
            out.push(h);
        }
        Ok(out)
    }

    pub fn free_descriptor_sets(&mut self, dev: u64, pool: u64, sets: &[u64]) -> VkResult<()> {
        const OP: &str = "vkFreeDescriptorSets";
        self.check_device(dev, OP)?;
        let flags = self
            .descriptor_pools
            .get(&pool)
            .filter(|p| p.dev == dev)
            .map(|p| p.flags)
            .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkDescriptorPool handle {pool:#x}")))?;
        if flags & VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT == 0 {
            return Err(VkFailure::validation(
                OP,
                format!("pool {pool:#x} was created without VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT"),
            ));
        }
        for &s in sets {
            if !matches!(self.descriptor_sets.get(&s), Some(set) if set.dev == dev && set.pool == pool) {
                return Err(VkFailure::validation(OP, format!("unknown VkDescriptorSet handle {s:#x} for pool {pool:#x}")));
            }
        }
        for &s in sets {
            let set = self.descriptor_sets.remove(&s).expect("checked set");
            let p = self.descriptor_pools.get_mut(&pool).expect("checked pool");
            for b in &set.bindings {
                if let Some(rem) = p.remaining.get_mut(&b.descriptor_type) {
                    *rem += b.descriptor_count;
                }
            }
            p.sets.retain(|x| *x != s);
        }
        Ok(())
    }

    pub fn reset_descriptor_pool(&mut self, dev: u64, pool: u64, flags: u32) -> VkResult<()> {
        const OP: &str = "vkResetDescriptorPool";
        self.check_device(dev, OP)?;
        if flags != 0 {
            return Err(VkFailure::validation(OP, format!("invalid flags {flags:#x}")));
        }
        let pool_sets = {
            let p = self
                .descriptor_pools
                .get(&pool)
                .filter(|p| p.dev == dev)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkDescriptorPool handle {pool:#x}")))?;
            p.sets.clone()
        };
        for s in &pool_sets {
            if let Some(set) = self.descriptor_sets.remove(s) {
                let p = self.descriptor_pools.get_mut(&pool).expect("checked pool");
                for b in &set.bindings {
                    if let Some(rem) = p.remaining.get_mut(&b.descriptor_type) {
                        *rem += b.descriptor_count;
                    }
                }
            }
        }
        if let Some(p) = self.descriptor_pools.get_mut(&pool) {
            p.sets.clear();
        }
        Ok(())
    }

    pub fn descriptor_binding_value(&self, set: u64, binding: u32, array_element: u32) -> Option<DescriptorWrite> {
        self.descriptor_sets
            .get(&set)
            .and_then(|s| s.writes.get(&(binding, array_element)).copied())
    }

    pub fn update_descriptor_sets(&mut self, dev: u64, writes: &[DescriptorWrite]) -> VkResult<()> {
        const OP: &str = "vkUpdateDescriptorSets";
        self.check_device(dev, OP)?;
        struct Checked {
            key: (u32, u32),
            ty: u32,
        }
        let mut checked = Vec::with_capacity(writes.len());
        for w in writes {
            let set = self
                .descriptor_sets
                .get(&w.set)
                .filter(|s| s.dev == dev)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkDescriptorSet handle {:#x}", w.set)))?;
            let binding = set
                .bindings
                .iter()
                .find(|b| b.binding == w.binding)
                .ok_or_else(|| VkFailure::validation(OP, format!("binding {} is not part of the set layout", w.binding)))?;
            if w.array_element >= binding.descriptor_count {
                return Err(VkFailure::validation(
                    OP,
                    format!(
                        "arrayElement {} is out of range for binding {} (descriptorCount {})",
                        w.array_element, w.binding, binding.descriptor_count
                    ),
                ));
            }
            match binding.descriptor_type {
                VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER
                | VK_DESCRIPTOR_TYPE_STORAGE_BUFFER
                | VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER_DYNAMIC
                | VK_DESCRIPTOR_TYPE_STORAGE_BUFFER_DYNAMIC => {
                    let handle = w
                        .buffer
                        .ok_or_else(|| VkFailure::validation(OP, format!("binding {} requires a buffer", w.binding)))?;
                    let b = self
                        .buffers
                        .get(&handle)
                        .filter(|b| b.dev == dev)
                        .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkBuffer handle {handle:#x}")))?;
                    if b.memory.is_none() {
                        return Err(VkFailure::validation(OP, format!("buffer {handle:#x} has no memory bound")));
                    }
                    validate_descriptor_buffer_range(w.offset, w.range, b.size, OP)
                        .map_err(|e| VkFailure::validation(OP, format!("{e:#}")))?;
                }
                VK_DESCRIPTOR_TYPE_SAMPLER => {
                    let handle = w
                        .sampler
                        .ok_or_else(|| VkFailure::validation(OP, format!("binding {} requires a sampler", w.binding)))?;
                    if !matches!(self.samplers.get(&handle), Some((d, _)) if *d == dev) {
                        return Err(VkFailure::validation(OP, format!("unknown VkSampler handle {handle:#x}")));
                    }
                }
                VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER
                | VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE
                | VK_DESCRIPTOR_TYPE_STORAGE_IMAGE
                | VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT => {
                    let view = w
                        .image
                        .ok_or_else(|| VkFailure::validation(OP, format!("binding {} requires an image view", w.binding)))?;
                    if !matches!(self.image_views.get(&view), Some(v) if v.dev == dev) {
                        return Err(VkFailure::validation(OP, format!("unknown VkImageView handle {view:#x}")));
                    }
                    if binding.descriptor_type == VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER {
                        let handle = w
                            .sampler
                            .ok_or_else(|| VkFailure::validation(OP, format!("binding {} requires a sampler", w.binding)))?;
                        if !matches!(self.samplers.get(&handle), Some((d, _)) if *d == dev) {
                            return Err(VkFailure::validation(OP, format!("unknown VkSampler handle {handle:#x}")));
                        }
                    }
                    if !is_valid_layout(w.image_layout) {
                        return Err(VkFailure::validation(OP, format!("invalid image layout {}", w.image_layout)));
                    }
                    validate_descriptor_image_layout(binding.descriptor_type, w.image_layout, OP)
                        .map_err(|e| VkFailure::validation(OP, format!("{e:#}")))?;
                }
                other => {
                    return Err(VkFailure::validation(
                        OP,
                        format!("descriptor type {other} (texel buffers) is not supported by the software model"),
                    ));
                }
            }
            checked.push(Checked { key: (w.binding, w.array_element), ty: binding.descriptor_type });
        }
        for (w, c) in writes.iter().zip(checked.iter()) {
            let set = self.descriptor_sets.get_mut(&w.set).expect("checked set");
            let mut stored = *w;
            stored.image_layout = if c.ty == VK_DESCRIPTOR_TYPE_SAMPLER { 0 } else { w.image_layout };
            set.writes.insert(c.key, stored);
        }
        Ok(())
    }

    // ---- samplers ----

    pub fn create_sampler(&mut self, dev: u64, desc: &SamplerDesc) -> VkResult<u64> {
        self.check_device(dev, "vkCreateSampler")?;
        validate_sampler(desc, self.device_info.limits.max_sampler_anisotropy)
            .map_err(|e| VkFailure::validation("vkCreateSampler", e))?;
        let live = self.samplers.values().filter(|(d, _)| *d == dev).count();
        if live >= self.device_info.limits.max_sampler_allocation_count as usize {
            return Err(VkFailure::new(
                "vkCreateSampler",
                VK_ERROR_OUT_OF_HOST_MEMORY,
                "maxSamplerAllocationCount reached",
            ));
        }
        let h = self.alloc_handle();
        self.samplers.insert(h, (dev, *desc));
        Ok(h)
    }

    pub fn destroy_sampler(&mut self, dev: u64, sampler: u64) -> VkResult<()> {
        const OP: &str = "vkDestroySampler";
        self.check_device(dev, OP)?;
        match self.samplers.get(&sampler) {
            Some((d, _)) if *d == dev => {
                self.samplers.remove(&sampler);
                Ok(())
            }
            Some(_) => Err(VkFailure::validation(OP, format!("VkSampler {sampler:#x} belongs to another device"))),
            None => Ok(()),
        }
    }

    // ---- fences / semaphores ----

    pub fn create_fence(&mut self, dev: u64, signaled: bool) -> VkResult<u64> {
        self.check_device(dev, "vkCreateFence")?;
        let h = self.alloc_handle();
        self.fences.insert(h, SoftFence { dev, signaled });
        Ok(h)
    }

    pub fn destroy_fence(&mut self, dev: u64, fence: u64) -> VkResult<()> {
        const OP: &str = "vkDestroyFence";
        self.check_device(dev, OP)?;
        match self.fences.get(&fence) {
            Some(f) if f.dev == dev => {
                self.fences.remove(&fence);
                Ok(())
            }
            Some(_) => Err(VkFailure::validation(OP, format!("VkFence {fence:#x} belongs to another device"))),
            None => Ok(()),
        }
    }

    pub fn fence_signaled(&self, fence: u64) -> Option<bool> {
        self.fences.get(&fence).map(|f| f.signaled)
    }

    pub fn reset_fences(&mut self, dev: u64, fences: &[u64]) -> VkResult<()> {
        const OP: &str = "vkResetFences";
        self.check_device(dev, OP)?;
        for &f in fences {
            let fence = self
                .fences
                .get(&f)
                .filter(|x| x.dev == dev)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkFence handle {f:#x}")))?;
            if self
                .command_buffers
                .values()
                .any(|cb| cb.pending_fence == Some(f) && cb.state == CommandBufferState::Pending)
            {
                return Err(VkFailure::validation(OP, format!("fence {f:#x} is still associated with a pending submission")));
            }
            let _ = fence;
        }
        for &f in fences {
            if let Some(fence) = self.fences.get_mut(&f) {
                fence.signaled = false;
            }
        }
        Ok(())
    }

    pub fn wait_for_fences(
        &mut self,
        dev: u64,
        fences: &[u64],
        wait_all: bool,
        timeout_ns: u64,
    ) -> VkResult<()> {
        const OP: &str = "vkWaitForFences";
        self.check_device(dev, OP)?;
        let mut signaled_any = false;
        for &f in fences {
            let fence = self
                .fences
                .get(&f)
                .filter(|x| x.dev == dev)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkFence handle {f:#x}")))?;
            signaled_any |= fence.signaled;
        }
        let ready = if wait_all {
            fences.iter().all(|f| self.fences.get(f).map(|x| x.signaled).unwrap_or(false))
        } else {
            signaled_any
        };
        if !ready {
            let _ = timeout_ns;
            return Err(VkFailure::new(OP, VK_TIMEOUT, "fence(s) not signaled in the software model"));
        }
        self.complete_pending_by_fences(fences);
        Ok(())
    }

    fn complete_pending_by_fences(&mut self, fences: &[u64]) {
        for cb in self.command_buffers.values_mut() {
            if cb.state == CommandBufferState::Pending {
                if let Some(f) = cb.pending_fence {
                    if fences.contains(&f) {
                        cb.state = CommandBufferState::Executable;
                        cb.pending_queue = None;
                        cb.pending_fence = None;
                    }
                }
            }
        }
    }

    pub fn get_fence_status(&self, dev: u64, fence: u64) -> VkResult<()> {
        const OP: &str = "vkGetFenceStatus";
        self.check_device(dev, OP)?;
        let f = self
            .fences
            .get(&fence)
            .filter(|x| x.dev == dev)
            .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkFence handle {fence:#x}")))?;
        if f.signaled {
            Ok(())
        } else {
            Err(VkFailure::new(OP, VK_NOT_READY, "fence is not signaled"))
        }
    }

    pub fn create_semaphore(&mut self, dev: u64) -> VkResult<u64> {
        self.check_device(dev, "vkCreateSemaphore")?;
        let h = self.alloc_handle();
        self.semaphores.insert(h, SoftSemaphore { dev, signaled: false });
        Ok(h)
    }

    pub fn destroy_semaphore(&mut self, dev: u64, semaphore: u64) -> VkResult<()> {
        const OP: &str = "vkDestroySemaphore";
        self.check_device(dev, OP)?;
        match self.semaphores.get(&semaphore) {
            Some(s) if s.dev == dev => {
                self.semaphores.remove(&semaphore);
                Ok(())
            }
            Some(_) => Err(VkFailure::validation(OP, format!("VkSemaphore {semaphore:#x} belongs to another device"))),
            None => Ok(()),
        }
    }

    pub fn semaphore_signaled(&self, semaphore: u64) -> Option<bool> {
        self.semaphores.get(&semaphore).map(|s| s.signaled)
    }

    // ---- queue submission ----

    pub fn queue_submit(
        &mut self,
        dev: u64,
        queue: u64,
        submits: &[SubmitInfo],
        fence: Option<u64>,
    ) -> VkResult<()> {
        const OP: &str = "vkQueueSubmit";
        let queue_family = self.check_device_queue(dev, queue, OP)?.family;
        if let Some(f) = fence {
            let fe = self
                .fences
                .get(&f)
                .filter(|x| x.dev == dev)
                .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkFence handle {f:#x}")))?;
            if fe.signaled {
                return Err(VkFailure::validation(OP, format!("fence {f:#x} is already signaled")));
            }
        }
        let mut pending_cbs: Vec<u64> = Vec::new();
        for s in submits {
            if s.wait_semaphores.len() != s.wait_stage_masks.len() {
                return Err(VkFailure::validation(OP, "waitSemaphoreCount != waitDstStageMask count"));
            }
            for &m in &s.wait_stage_masks {
                validate_stage_mask(m, "waitDstStageMask").map_err(|e| VkFailure::validation(OP, format!("{e:#}")))?;
            }
            for &sem in &s.wait_semaphores {
                if !matches!(self.semaphores.get(&sem), Some(x) if x.dev == dev) {
                    return Err(VkFailure::validation(OP, format!("unknown VkSemaphore handle {sem:#x}")));
                }
            }
            for &cbh in &s.command_buffers {
                let (state, usage, pool, pending_state) = {
                    let cb = self
                        .command_buffers
                        .get(&cbh)
                        .filter(|x| x.dev == dev)
                        .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkCommandBuffer handle {cbh:#x}")))?;
                    (cb.state, cb.usage, cb.pool, cb.state == CommandBufferState::Pending)
                };
                let pool_family = self
                    .command_pools
                    .get(&pool)
                    .map(|p| p.family)
                    .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkCommandPool handle {pool:#x}")))?;
                if pool_family != queue_family {
                    return Err(VkFailure::validation(
                        OP,
                        format!(
                            "command buffer {cbh:#x} comes from pool family {pool_family} but the queue is from family {queue_family}"
                        ),
                    ));
                }
                let ok = match state {
                    CommandBufferState::Executable => true,
                    CommandBufferState::Pending => usage & VK_COMMAND_BUFFER_USAGE_SIMULTANEOUS_USE_BIT != 0,
                    _ => false,
                };
                if !ok {
                    let _ = pending_state;
                    return Err(VkFailure::validation(
                        OP,
                        format!("command buffer {cbh:#x} is in state {state:?}, expected Executable"),
                    ));
                }
                pending_cbs.push(cbh);
            }
            for &sem in &s.signal_semaphores {
                let x = self
                    .semaphores
                    .get(&sem)
                    .filter(|x| x.dev == dev)
                    .ok_or_else(|| VkFailure::validation(OP, format!("unknown VkSemaphore handle {sem:#x}")))?;
                if x.signaled {
                    return Err(VkFailure::validation(OP, format!("signal semaphore {sem:#x} is already signaled")));
                }
            }
            for (i, &a) in s.signal_semaphores.iter().enumerate() {
                if s.signal_semaphores[..i].contains(&a) || s.wait_semaphores.contains(&a) {
                    return Err(VkFailure::validation(
                        OP,
                        format!("semaphore {a:#x} is duplicated within the same submit"),
                    ));
                }
            }
        }
        for s in submits {
            for &sem in &s.wait_semaphores {
                if let Some(x) = self.semaphores.get_mut(&sem) {
                    x.signaled = false;
                }
            }
            for &sem in &s.signal_semaphores {
                if let Some(x) = self.semaphores.get_mut(&sem) {
                    x.signaled = true;
                }
            }
        }
        for cbh in pending_cbs {
            if let Some(cb) = self.command_buffers.get_mut(&cbh) {
                cb.state = CommandBufferState::Pending;
                cb.pending_queue = Some(queue);
                cb.pending_fence = fence;
            }
        }
        if let Some(f) = fence {
            if let Some(fe) = self.fences.get_mut(&f) {
                fe.signaled = true;
            }
        }
        self.submit_count += 1;
        Ok(())
    }

    pub fn queue_wait_idle(&mut self, dev: u64, queue: u64) -> VkResult<()> {
        const OP: &str = "vkQueueWaitIdle";
        self.check_device_queue(dev, queue, OP)?;
        for cb in self.command_buffers.values_mut() {
            if cb.dev == dev && cb.pending_queue == Some(queue) {
                cb.state = CommandBufferState::Executable;
                cb.pending_queue = None;
                cb.pending_fence = None;
            }
        }
        Ok(())
    }

    pub fn device_wait_idle(&mut self, dev: u64) -> VkResult<()> {
        const OP: &str = "vkDeviceWaitIdle";
        self.check_device(dev, OP)?;
        for cb in self.command_buffers.values_mut() {
            if cb.dev == dev && cb.state == CommandBufferState::Pending {
                cb.state = CommandBufferState::Executable;
                cb.pending_queue = None;
                cb.pending_fence = None;
            }
        }
        Ok(())
    }
}
