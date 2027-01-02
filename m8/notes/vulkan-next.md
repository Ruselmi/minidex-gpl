# Vulkan bridge expansion (`vulkan-next`)

Files:

- `m8/src/vulkan_hw.rs` — extended host ICD bridge + GPU-free `SoftwareVulkan` state machine.
- `m8/tests/m8_vulkan_next.rs` — GPU-free tests (error mapping, parser layouts, state machine).
- `m8/notes/vulkan-next.md` — this note.

No changes to `lib.rs`, `Cargo.toml`, `hle_thunks.rs` or any peer file. `VulkanHostBridge`'s
existing public API (`load`, `enumerate_instance_version`, `create_instance`, `destroy_instance`,
`enumerate_physical_devices`, `get_physical_device_properties_bytes`,
`get_queue_family_properties_bytes`, `create_device`, `destroy_device`, `get_device_queue`,
`create_shader_module`, `destroy_shader_module`) keeps its signatures; only its error text now
uses the mapped `VkFailure` form (`<op> failed: VK_ERROR_... (<code>)`).

## Error mapping

- All core `VkResult` codes are exposed as `VK_*` constants.
- `vk_result_name(rc)`, `vk_result_description(rc)`, `vk_result_kind(rc) -> VkErrorKind`.
- `VkErrorKind` classifies codes (`OutOfDeviceMemory`, `DeviceLost`, `ValidationFailed`,
  `OutOfPoolMemory`, `Timeout`, `NotReady`, ...) with `is_fatal_device_error()`,
  `is_out_of_memory()`, `is_validation()`.
- `VkFailure { op, code, detail }` implements `Display`/`Error` and converts into
  `anyhow::Error` (so `?` works in the bridge). `vk_check(op, rc) -> VkResult<()>`,
  `VkFailure::validation(op, detail)` (code `VK_ERROR_VALIDATION_FAILED_EXT`) for model errors.
- All hardware bridge calls now go through `vk_check`; null-handle results are reported as
  explicit `bail!`s.

## Device / queue family / memory info

- `PhysicalDeviceInfo` + `DeviceLimits` parsed from the raw 824-byte properties blob
  (`parse_physical_device_properties`), with compile-time `offset_of!`/`size_of` assertions
  (limits at offset 296, sparse at 800). Includes a1–2D/3D/cube/layers limits, allocation and
  sampler counts, descriptor caps, compute caps, `maxSamplerAnisotropy`, alignment limits,
  framebuffer caps, `timestampPeriod`, `nonCoherentAtomSize`.
- `QueueFamilyInfo` parsed from 24-byte entries (`parse_queue_family_properties`), with
  `supports_graphics/compute/transfer/sparse_binding`.
- `MemoryProperties`/`MemoryType`/`MemoryHeap` parsed from the 520-byte
  `VkPhysicalDeviceMemoryProperties` blob (`parse_memory_properties`), with
  `find_memory_type(bits, required_flags)`, `find_memory_type_preferred(...)`, `heap_size(idx)`.
- Hardware: `physical_device_info(phys)`, `queue_family_info(phys)`, `memory_properties(phys)`,
  `device_memory_properties(dev)`, `device_limits(dev)`. The device creation path now fetches
  and caches memory properties + limits per device (used by `allocate_memory_for` and
  `create_sampler`).

## Hardware bridge additions (`VulkanHostBridge`)

All new ICD symbols are core Vulkan 1.0 and are required by `load()`.

| Area | Methods |
| --- | --- |
| Buffers/images | `create_buffer`, `destroy_buffer`, `buffer_memory_requirements`, `create_image`, `destroy_image`, `image_memory_requirements`, `create_image_view`, `destroy_image_view` |
| Memory | `allocate_memory`, `allocate_memory_for`, `free_memory`, `bind_buffer_memory`, `bind_image_memory`, `map_memory`, `unmap_memory`, `flush_mapped_memory_ranges`, `invalidate_mapped_memory_ranges` |
| Staging | `staging_upload_buffer`, `staging_readback_buffer`, `staging_upload_image`, `staging_readback_image` |
| Command buffers | `create_command_pool`, `destroy_command_pool`, `allocate_command_buffers`, `free_command_buffers`, `reset_command_pool`, `reset_command_buffer`, `begin_command_buffer`, `end_command_buffer`, `cmd_pipeline_barrier` |
| Descriptors | `create_descriptor_set_layout`, `destroy_descriptor_set_layout`, `create_descriptor_pool`, `destroy_descriptor_pool`, `allocate_descriptor_sets`, `free_descriptor_sets`, `reset_descriptor_pool`, `update_descriptor_sets` |
| Samplers | `create_sampler`, `destroy_sampler` |
| Sync | `create_fence`, `destroy_fence`, `reset_fences`, `wait_for_fences`, `get_fence_status`, `create_semaphore`, `destroy_semaphore` |
| Queues | `queue_submit`, `queue_wait_idle`, `device_wait_idle` |

Tracking performed by the bridge: device ownership for every handle, buffer/image memory
binding, memory allocation type/flags and mapped range, command buffer state
(`Initial -> Recording -> Executable -> Pending -> Executable`), fence/semaphore signaled state,
descriptor pool live sets, descriptor layout bindings. `destroy_device`/`Drop` release every
child handle before destroying the device (shader modules, command pools, descriptor pools, image
views, images, buffers, memory, ...).

Notes / limitations for the hardware path:

- `staging_upload_image` / `staging_readback_image` only support `VK_IMAGE_TILING_LINEAR`
  (CPU copy through mapped memory); `OPTIMAL` images need a real `vkCmdCopyBufferToImage` path.
- `update_descriptor_sets` supports the four buffer descriptor types, `SAMPLER`,
  `COMBINED_IMAGE_SAMPLER`, `SAMPLED_IMAGE`, `STORAGE_IMAGE`, `INPUT_ATTACHMENT`. Texel buffer
  descriptors are rejected with a clear error (no buffer views exist yet).
- Hardware `staging_*` maps the allocation for the duration of the copy when the caller has not
  mapped it, honours `HOST_COHERENT`, and flushes/invalidates non-coherent memory.
- `cmd_pipeline_barrier` validates stage/access/dependency masks, buffer/image handles and
  ranges before calling the ICD.

## Shared description types

`MemoryRequirements`, `CommandBufferState`, `DescriptorBinding`, `DescriptorWrite`,
`SamplerDesc` (+ `validate_sampler`), `MemoryBarrier`, `BufferBarrier`, `ImageBarrier`,
`SubmitInfo`, `ImageDesc` (with `ImageDesc::rgba8`), `MappedRange`, `format_block_size`.
`validate_descriptor_bindings` and the barrier/range validators are shared by both backends.

## `SoftwareVulkan` — GPU-free state machine

`SoftwareVulkan::new()` models a complete Vulkan 1.0 device without loading an ICD:

- Synthetic physical device: `minidex-soft-vulkan`, vendor `0x4D38534F`, CPU type, one queue
  family (graphics|compute|transfer, 2 queues), heap 0 = 128 MiB device-local, heap 1 = 64 MiB
  host-visible, memory types: 0 device-local, 1 host-visible|coherent, 2 host-visible|cached.
- Instance/physical device/device/queue lifecycle with duplicate/unknown family checks.
- Buffers (alignment 16), images (RGBA8/R8/RG8/R16F/R32F/RGBA32F block sizes, 1 mip/1 layer),
  image views, heap-accounted memory allocation (`VK_ERROR_OUT_OF_DEVICE_MEMORY` on overflow),
  mapping/unmapping ranges, flush/invalidate range validation, binding rules
  (`memoryTypeBits`, alignment, size).
- Buffer and image staging copies read/write the backing bytes of mapped host-visible memory;
  image staging enforces layouts (upload needs `GENERAL`/`TRANSFER_DST_OPTIMAL`, readback needs
  `GENERAL`/`TRANSFER_SRC_OPTIMAL`), supports `rowPitch` padding, and tracks layout changes made
  through `cmd_pipeline_barrier`.
- Command pool rules (single recording CB per pool, reset flag required for
  `reset_command_buffer`, pending CBs block reset/free/destroy), command buffer transitions,
  one-time/simultaneous-use submit semantics, fence/semaphore signaling and consumption,
  `wait_for_fences` returning `VK_TIMEOUT`/`VK_NOT_READY`, and pending completion on fence wait,
  `queue_wait_idle` or `device_wait_idle`.
- Descriptor layouts (unique bindings, valid types, non-zero counts, input attachment count 1,
  valid stage flags), pools (`maxSets` + per-type capacity, `VK_ERROR_OUT_OF_POOL_MEMORY`),
  set allocate/free/reset, and update validation (binding exists, array element in range,
  buffer bound + range, sampler/view exist, layout rules per descriptor type).
- Sampler validation: filters, mipmap/address modes, finite LOD bias, anisotropy range vs device
  limit, compare op, border colour, unnormalized-coordinate constraints.

All validation failures carry `VK_ERROR_VALIDATION_FAILED_EXT`; capacity failures carry the real
`VK_ERROR_OUT_OF_POOL_MEMORY` / `VK_ERROR_OUT_OF_DEVICE_MEMORY` code so callers can map them.

## Tests (`m8/tests/m8_vulkan_next.rs`)

Run with `cargo test --test m8_vulkan_next` from `m8/`. None of the tests call
`VulkanHostBridge::load()`, so they pass on machines without a Vulkan loader/GPU.

Coverage: result mapping + `anyhow` conversion; raw 824/520/24-byte parser layouts and
truncation errors; instance/device/queue lifecycle; memory bind/map/staging/flush/heap OOM;
image layout transitions + padded uploads + image views; command buffer state machine; fences
and simultaneous-use submissions; semaphore state; pipeline barrier validation; descriptor
layout/pool/set/update validation; sampler validation; device destruction purging.

## Integration notes (for `hle_thunks.rs` / next wave)

- Guest `libvulkan.so` thunks can now forward `vkCreateBuffer`…`vkQueueSubmit` to
  `VulkanHostBridge` and keep the existing synthetic-fallback style on `Err`.
- On machines without `vulkan-1.dll`/`libvulkan.so.1`, `VulkanHostBridge::load()` still fails;
  `SoftwareVulkan` is the drop-in device-level fallback (same method names, `VkResult<T>`
  errors convertible to `anyhow` via `?`).
- Handle values are opaque `u64`s in both backends; they are not the raw Vulkan handles.
