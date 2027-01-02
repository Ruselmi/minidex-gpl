// SPDX-License-Identifier: GPL-3.0-or-later
//! GPU-free tests for the extended Vulkan bridge: VkResult error mapping,
//! physical-device / queue-family / memory property parsing, and the
//! `SoftwareVulkan` state machine covering command buffer recording,
//! pipeline barriers, descriptor sets/layouts, samplers, fences/semaphores,
//! memory allocation/map/unmap tracking and image/buffer staging.
//!
//! None of these tests load an ICD or touch a real GPU.

use minidex_m8::vulkan_hw_ext::*;

fn soft_device() -> (SoftwareVulkan, u64, u64, u64) {
    let mut vk = SoftwareVulkan::new();
    let inst = vk.create_instance("m8-vulkan-next", VK_API_VERSION_1_0).unwrap();
    let phys = vk.enumerate_physical_devices(inst).unwrap()[0];
    let dev = vk.create_device(phys, &[0]).unwrap();
    let queue = vk.get_device_queue(dev, 0, 0).unwrap();
    (vk, phys, dev, queue)
}

fn put_u32(buf: &mut [u8], offset: usize, value: u32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(buf: &mut [u8], offset: usize, value: u64) {
    buf[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn put_f32(buf: &mut [u8], offset: usize, value: f32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn error_mapping_names_kinds_and_anyhow_conversion() {
    assert_eq!(vk_result_name(VK_SUCCESS), "VK_SUCCESS");
    assert_eq!(vk_result_name(VK_NOT_READY), "VK_NOT_READY");
    assert_eq!(vk_result_name(VK_ERROR_OUT_OF_HOST_MEMORY), "VK_ERROR_OUT_OF_HOST_MEMORY");
    assert_eq!(vk_result_name(VK_ERROR_OUT_OF_DEVICE_MEMORY), "VK_ERROR_OUT_OF_DEVICE_MEMORY");
    assert_eq!(vk_result_name(VK_ERROR_DEVICE_LOST), "VK_ERROR_DEVICE_LOST");
    assert_eq!(vk_result_name(VK_ERROR_OUT_OF_POOL_MEMORY), "VK_ERROR_OUT_OF_POOL_MEMORY");
    assert_eq!(vk_result_name(VK_ERROR_VALIDATION_FAILED_EXT), "VK_ERROR_VALIDATION_FAILED_EXT");
    assert_eq!(vk_result_name(-424_242), "VK_ERROR_UNRECOGNIZED");
    assert!(!vk_result_description(VK_ERROR_DEVICE_LOST).is_empty());
    assert!(!vk_result_description(VK_ERROR_VALIDATION_FAILED_EXT).is_empty());

    assert_eq!(vk_result_kind(VK_SUCCESS), VkErrorKind::Success);
    assert_eq!(vk_result_kind(VK_NOT_READY), VkErrorKind::NotReady);
    assert_eq!(vk_result_kind(VK_TIMEOUT), VkErrorKind::Timeout);
    assert_eq!(vk_result_kind(VK_ERROR_OUT_OF_HOST_MEMORY), VkErrorKind::OutOfHostMemory);
    assert_eq!(vk_result_kind(VK_ERROR_OUT_OF_DEVICE_MEMORY), VkErrorKind::OutOfDeviceMemory);
    assert_eq!(vk_result_kind(VK_ERROR_DEVICE_LOST), VkErrorKind::DeviceLost);
    assert_eq!(vk_result_kind(VK_ERROR_FORMAT_NOT_SUPPORTED), VkErrorKind::FormatNotSupported);
    assert_eq!(vk_result_kind(VK_ERROR_OUT_OF_POOL_MEMORY), VkErrorKind::OutOfPoolMemory);
    assert_eq!(vk_result_kind(VK_ERROR_VALIDATION_FAILED_EXT), VkErrorKind::ValidationFailed);
    assert_eq!(vk_result_kind(-7), VkErrorKind::ExtensionNotPresent);
    assert_eq!(vk_result_kind(-424_242), VkErrorKind::Unknown(-424_242));

    assert!(vk_result_kind(VK_ERROR_DEVICE_LOST).is_fatal_device_error());
    assert!(vk_result_kind(VK_ERROR_OUT_OF_DEVICE_MEMORY).is_out_of_memory());
    assert!(vk_result_kind(VK_ERROR_OUT_OF_HOST_MEMORY).is_out_of_memory());
    assert!(vk_result_kind(VK_ERROR_VALIDATION_FAILED_EXT).is_validation());
    assert!(!vk_result_kind(VK_ERROR_FORMAT_NOT_SUPPORTED).is_validation());
    assert!(!vk_result_kind(VK_SUCCESS).is_fatal_device_error());

    assert!(vk_check("vkCreateInstance", VK_SUCCESS).is_ok());
    let err = vk_check("vkCreateDevice", VK_ERROR_INITIALIZATION_FAILED).unwrap_err();
    assert_eq!(err.op, "vkCreateDevice");
    assert_eq!(err.code, VK_ERROR_INITIALIZATION_FAILED);
    assert_eq!(err.kind(), VkErrorKind::InitializationFailed);
    assert_eq!(err.name(), "VK_ERROR_INITIALIZATION_FAILED");
    let text = err.to_string();
    assert!(text.contains("vkCreateDevice"), "{text}");
    assert!(text.contains("VK_ERROR_INITIALIZATION_FAILED"), "{text}");
    assert!(text.contains("-3"), "{text}");

    let validation = VkFailure::validation("vkBeginCommandBuffer", "state is Executable");
    assert!(validation.is_validation());
    assert_eq!(validation.code, VK_ERROR_VALIDATION_FAILED_EXT);
    assert!(validation.to_string().contains("state is Executable"));

    let any: anyhow::Error = err.into();
    assert!(any.to_string().contains("VK_ERROR_INITIALIZATION_FAILED"));

    let oom = VkFailure::new("vkAllocateMemory", VK_ERROR_OUT_OF_DEVICE_MEMORY, "heap exhausted");
    assert!(oom.is_out_of_memory());
    assert!(!oom.is_device_lost());
    let lost = VkFailure::new("vkQueueSubmit", VK_ERROR_DEVICE_LOST, "");
    assert!(lost.is_device_lost());
    assert_eq!(lost.to_string(), "vkQueueSubmit failed: VK_ERROR_DEVICE_LOST (-4)");
}

#[test]
fn parse_physical_device_properties_reads_limits_and_name() {
    let mut raw = vec![0u8; VK_PHYSICAL_DEVICE_PROPERTIES_SIZE];
    put_u32(&mut raw, 0, (1 << 22) | (2 << 12));
    put_u32(&mut raw, 4, 0x1234);
    put_u32(&mut raw, 8, 0x1002);
    put_u32(&mut raw, 12, 0x73DF);
    put_u32(&mut raw, 16, 2);
    raw[20..28].copy_from_slice(b"Test GPU");
    for (i, b) in raw[276..292].iter_mut().enumerate() {
        *b = i as u8;
    }
    // limits start at offset 296.
    put_u32(&mut raw, 296 + 0, 4096); // maxImageDimension1D
    put_u32(&mut raw, 300, 8192); // maxImageDimension2D
    put_u32(&mut raw, 304, 2048); // maxImageDimension3D
    put_u32(&mut raw, 332, 4096); // maxMemoryAllocationCount
    put_u32(&mut raw, 336, 1024); // maxSamplerAllocationCount
    put_u64(&mut raw, 344, 1024); // bufferImageGranularity
    put_u64(&mut raw, 352, 0x1_0000_0000); // sparseAddressSpaceSize
    put_u32(&mut raw, 296 + 220, 65535); // maxComputeWorkGroupCount[0]
    put_u32(&mut raw, 296 + 224, 65535);
    put_u32(&mut raw, 296 + 228, 65535);
    put_u32(&mut raw, 296 + 232, 1024); // maxComputeWorkGroupInvocations
    put_u32(&mut raw, 296 + 236, 1024); // maxComputeWorkGroupSize[0]
    put_f32(&mut raw, 296 + 272, 16.0); // maxSamplerAnisotropy
    put_u64(&mut raw, 296 + 304, 64); // minMemoryMapAlignment
    put_u64(&mut raw, 296 + 312, 4); // minTexelBufferOffsetAlignment
    put_u64(&mut raw, 296 + 320, 256); // minUniformBufferOffsetAlignment
    put_u64(&mut raw, 296 + 496, 64); // nonCoherentAtomSize
    put_u32(&mut raw, 688, 8); // maxColorAttachments
    put_f32(&mut raw, 720, 2.5); // timestampPeriod

    let info = parse_physical_device_properties(&raw).unwrap();
    assert_eq!(info.device_name, "Test GPU");
    assert_eq!(info.api_version, (1 << 22) | (2 << 12));
    assert_eq!(api_version_major(info.api_version), 1);
    assert_eq!(api_version_minor(info.api_version), 2);
    assert_eq!(api_version_patch(info.api_version), 0);
    assert_eq!(info.driver_version, 0x1234);
    assert_eq!(info.vendor_id, 0x1002);
    assert_eq!(info.device_id, 0x73DF);
    assert_eq!(info.device_type, 2);
    assert_eq!(device_type_name(info.device_type), "discrete-gpu");
    assert_eq!(device_type_name(4), "cpu");
    let uuid: Vec<u8> = (0..16u8).collect();
    assert_eq!(&info.pipeline_cache_uuid[..], &uuid[..]);
    assert_eq!(info.limits.max_image_dimension_1d, 4096);
    assert_eq!(info.limits.max_image_dimension_2d, 8192);
    assert_eq!(info.limits.max_image_dimension_3d, 2048);
    assert_eq!(info.limits.max_memory_allocation_count, 4096);
    assert_eq!(info.limits.max_sampler_allocation_count, 1024);
    assert_eq!(info.limits.buffer_image_granularity, 1024);
    assert_eq!(info.limits.sparse_address_space_size, 0x1_0000_0000);
    assert_eq!(info.limits.max_compute_work_group_count, [65535, 65535, 65535]);
    assert_eq!(info.limits.max_compute_work_group_invocations, 1024);
    assert_eq!(info.limits.max_compute_work_group_size[0], 1024);
    assert_eq!(info.limits.max_sampler_anisotropy, 16.0);
    assert_eq!(info.limits.min_memory_map_alignment, 64);
    assert_eq!(info.limits.min_uniform_buffer_offset_alignment, 256);
    assert_eq!(info.limits.non_coherent_atom_size, 64);
    assert_eq!(info.limits.max_color_attachments, 8);
    assert_eq!(info.limits.timestamp_period, 2.5);

    // A truncated blob is rejected instead of reading out of bounds.
    let err = parse_physical_device_properties(&raw[..800]).unwrap_err();
    assert_eq!(err.code, VK_ERROR_INITIALIZATION_FAILED);
}

#[test]
fn parse_queue_families_and_memory_properties() {
    let mut qf = vec![0u8; 2 * VK_QUEUE_FAMILY_PROPERTIES_SIZE];
    put_u32(&mut qf, 0, VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT | VK_QUEUE_TRANSFER_BIT);
    put_u32(&mut qf, 4, 2);
    put_u32(&mut qf, 8, 64);
    put_u32(&mut qf, 12, 1);
    put_u32(&mut qf, 16, 2);
    put_u32(&mut qf, 20, 3);
    put_u32(&mut qf, 24, VK_QUEUE_TRANSFER_BIT);
    put_u32(&mut qf, 28, 1);
    put_u32(&mut qf, 32, 32);
    let families = parse_queue_family_properties(&qf).unwrap();
    assert_eq!(families.len(), 2);
    assert_eq!(families[0].index, 0);
    assert_eq!(families[0].queue_count, 2);
    assert_eq!(families[0].timestamp_valid_bits, 64);
    assert_eq!(families[0].min_image_transfer_granularity, [1, 2, 3]);
    assert!(families[0].supports_graphics());
    assert!(families[0].supports_compute());
    assert!(families[0].supports_transfer());
    assert!(!families[0].supports_sparse_binding());
    assert_eq!(families[1].index, 1);
    assert!(!families[1].supports_graphics());
    assert!(families[1].supports_transfer());
    assert_eq!(families[1].timestamp_valid_bits, 32);
    let err = parse_queue_family_properties(&qf[..20]).unwrap_err();
    assert_eq!(err.code, VK_ERROR_INITIALIZATION_FAILED);

    let mut mp = vec![0u8; VK_PHYSICAL_DEVICE_MEMORY_PROPERTIES_SIZE];
    put_u32(&mut mp, 0, 3);
    let types = [(VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, 0u32), (0x6, 1), (0xA, 1)];
    for (i, (flags, heap)) in types.iter().enumerate() {
        put_u32(&mut mp, 4 + i * 8, *flags);
        put_u32(&mut mp, 8 + i * 8, *heap);
    }
    put_u32(&mut mp, 260, 2);
    put_u64(&mut mp, 264, 0x1000_0000);
    put_u32(&mut mp, 272, VK_MEMORY_HEAP_DEVICE_LOCAL_BIT);
    put_u64(&mut mp, 280, 0x0800_0000);
    put_u32(&mut mp, 288, 0);

    let props = parse_memory_properties(&mp).unwrap();
    assert_eq!(props.memory_types.len(), 3);
    assert_eq!(props.memory_heaps.len(), 2);
    assert!(props.memory_types[0].is_device_local());
    assert!(props.memory_types[1].is_host_visible());
    assert!(props.memory_types[1].is_host_coherent());
    assert!(props.memory_types[2].is_host_cached());
    assert!(!props.memory_types[2].is_host_coherent());
    assert!(props.memory_heaps[0].is_device_local());
    assert_eq!(props.heap_size(0), Some(0x1000_0000));
    assert_eq!(props.heap_size(1), Some(0x0800_0000));
    assert_eq!(
        props.find_memory_type(0b111, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT),
        Some(1)
    );
    assert_eq!(props.find_memory_type(0b001, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT), None);
    assert_eq!(
        props.find_memory_type_preferred(0b111, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT, VK_MEMORY_PROPERTY_HOST_CACHED_BIT),
        Some(2)
    );
    assert!(parse_memory_properties(&mp[..500]).is_err());
}

#[test]
fn software_instance_device_and_queue_lifecycle() {
    let mut vk = SoftwareVulkan::new();
    let inst = vk.create_instance("m8-vulkan-next", VK_API_VERSION_1_0).unwrap();
    let phys_devs = vk.enumerate_physical_devices(inst).unwrap();
    assert_eq!(phys_devs.len(), 1);
    let phys = phys_devs[0];
    let info = vk.physical_device_info(phys).unwrap();
    assert_eq!(info.device_name, "minidex-soft-vulkan");
    assert_eq!(info.device_type, 4);
    assert_eq!(api_version_major(info.api_version), 1);
    assert_eq!(info.limits.max_sampler_anisotropy, 16.0);
    let qfs = vk.queue_family_info(phys).unwrap();
    assert_eq!(qfs.len(), 1);
    assert!(qfs[0].supports_graphics() && qfs[0].supports_compute() && qfs[0].supports_transfer());
    assert_eq!(qfs[0].queue_count, 2);
    let mem = vk.memory_properties(phys).unwrap();
    assert_eq!(mem.memory_types.len(), 3);
    assert_eq!(mem.heap_size(0), Some(128 * 1024 * 1024));

    assert!(vk.create_device(phys, &[]).is_err());
    assert!(vk.create_device(phys, &[7]).is_err());
    assert!(vk.create_device(phys, &[0, 0]).is_err());
    let dev = vk.create_device(phys, &[0]).unwrap();
    let q0 = vk.get_device_queue(dev, 0, 0).unwrap();
    let q1 = vk.get_device_queue(dev, 0, 1).unwrap();
    assert_ne!(q0, q1);
    assert_eq!(q0, vk.get_device_queue(dev, 0, 0).unwrap());
    assert!(vk.get_device_queue(dev, 0, 2).unwrap_err().is_validation());
    assert!(vk.get_device_queue(dev, 1, 0).unwrap_err().is_validation());
    assert!(vk.create_buffer(0xDEAD, 16, VK_BUFFER_USAGE_TRANSFER_SRC_BIT).is_err());

    // A second device gets independent handles; destroying one keeps the other.
    let dev2 = vk.create_device(phys, &[0]).unwrap();
    let buf2 = vk.create_buffer(dev2, 32, VK_BUFFER_USAGE_TRANSFER_SRC_BIT).unwrap();
    vk.destroy_device(dev).unwrap();
    assert!(vk.create_buffer(dev, 16, VK_BUFFER_USAGE_TRANSFER_SRC_BIT).is_err());
    assert!(vk.buffer_memory_requirements(dev2, buf2).is_ok());
    vk.destroy_device(dev2).unwrap();
    vk.destroy_instance(inst).unwrap();
    assert!(vk.enumerate_physical_devices(inst).is_err());
    assert!(vk.physical_device_info(phys).is_err());
}

#[test]
fn software_memory_binding_mapping_and_buffer_staging() {
    let (mut vk, _phys, dev, _q) = soft_device();
    let buf = vk
        .create_buffer(dev, 256, VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT)
        .unwrap();
    assert!(vk.create_buffer(dev, 0, VK_BUFFER_USAGE_TRANSFER_SRC_BIT).is_err());
    assert!(vk.create_buffer(dev, 16, 0).is_err());
    assert!(vk.create_buffer(dev, 16, 1 << 30).is_err());
    let reqs = vk.buffer_memory_requirements(dev, buf).unwrap();
    assert_eq!(reqs.size, 256);
    assert_eq!(reqs.alignment, 16);

    let device_local = 0u32;
    let host_coherent = 1u32;
    let host_cached = 2u32;

    // staging before memory is bound or mapped fails
    assert!(vk.staging_upload_buffer(dev, buf, 0, &[1, 2, 3]).is_err());
    assert!(vk.allocate_memory(dev, 64, 9).unwrap_err().is_validation());
    let mem = vk.allocate_memory_for(dev, reqs, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT).unwrap();
    assert!(vk.bind_buffer_memory(dev, buf, mem, 8).unwrap_err().is_validation());
    vk.bind_buffer_memory(dev, buf, mem, 0).unwrap();
    assert!(vk.bind_buffer_memory(dev, buf, mem, 0).is_err());
    assert!(vk.free_memory(dev, mem).is_err());
    assert!(vk.staging_upload_buffer(dev, buf, 0, &[1, 2, 3, 4]).is_err());

    vk.map_memory(dev, mem, 0, VK_WHOLE_SIZE).unwrap();
    assert!(vk.is_mapped(mem));
    assert!(vk.map_memory(dev, mem, 0, VK_WHOLE_SIZE).is_err());
    vk.staging_upload_buffer(dev, buf, 4, &[0xAA, 0xBB, 0xCC]).unwrap();
    assert_eq!(
        vk.staging_readback_buffer(dev, buf, 0, 8).unwrap(),
        vec![0, 0, 0, 0, 0xAA, 0xBB, 0xCC, 0]
    );
    assert!(vk.staging_upload_buffer(dev, buf, 254, &[0, 1, 2, 3]).is_err());
    assert!(vk.staging_readback_buffer(dev, buf, 250, 10).is_err());

    // partial mapping restricts staging and flush/invalidate ranges
    vk.unmap_memory(dev, mem).unwrap();
    assert!(!vk.is_mapped(mem));
    assert!(vk.unmap_memory(dev, mem).is_err());
    vk.map_memory(dev, mem, 0, 16).unwrap();
    assert!(vk.staging_upload_buffer(dev, buf, 20, &[1]).is_err());
    vk.staging_upload_buffer(dev, buf, 4, &[9]).unwrap();
    vk.flush_mapped_memory_ranges(dev, &[MappedRange { memory: mem, offset: 0, size: 16 }]).unwrap();
    vk.invalidate_mapped_memory_ranges(dev, &[MappedRange { memory: mem, offset: 0, size: 16 }]).unwrap();
    assert!(vk
        .flush_mapped_memory_ranges(dev, &[MappedRange { memory: mem, offset: 8, size: 16 }])
        .unwrap_err()
        .is_validation());
    vk.unmap_memory(dev, mem).unwrap();
    assert!(vk
        .flush_mapped_memory_ranges(dev, &[MappedRange { memory: mem, offset: 0, size: 16 }])
        .unwrap_err()
        .is_validation());

    // non-coherent host-visible type is tracked independently
    let mem2 = vk.allocate_memory(dev, 64, host_cached).unwrap();
    vk.map_memory(dev, mem2, 0, VK_WHOLE_SIZE).unwrap();
    vk.unmap_memory(dev, mem2).unwrap();
    vk.free_memory(dev, mem2).unwrap();

    // device-local memory can be bound but not mapped
    let dl = vk.allocate_memory(dev, 256, device_local).unwrap();
    let buf2 = vk.create_buffer(dev, 256, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT).unwrap();
    assert!(vk.bind_buffer_memory(dev, buf2, dl, 0).is_ok());
    assert!(vk.map_memory(dev, dl, 0, VK_WHOLE_SIZE).unwrap_err().is_validation());
    assert_eq!(vk.buffer_memory_requirements(dev, buf2).unwrap().size, 256);

    // heap accounting and OOM
    assert_eq!(vk.memory_heap_usage(dev, 1), Some(256));
    assert_eq!(vk.memory_heap_usage(dev, 0), Some(256));
    let big = vk.allocate_memory(dev, 64 * 1024 * 1024, host_coherent).unwrap_err();
    assert_eq!(big.code, VK_ERROR_OUT_OF_DEVICE_MEMORY);
    assert!(big.is_out_of_memory());

    vk.destroy_buffer(dev, buf).unwrap();
    vk.destroy_buffer(dev, buf2).unwrap();
    vk.free_memory(dev, mem).unwrap();
    vk.free_memory(dev, dl).unwrap();
    assert_eq!(vk.memory_heap_usage(dev, 1), Some(0));
    assert_eq!(vk.memory_heap_usage(dev, 0), Some(0));
}

#[test]
fn software_image_staging_requires_layout_transitions() {
    let (mut vk, _phys, dev, _q) = soft_device();
    let desc = ImageDesc::rgba8(
        4,
        4,
        VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_SAMPLED_BIT,
    );
    let img = vk.create_image(dev, &desc).unwrap();
    assert_eq!(vk.image_layout(img), Some(VK_IMAGE_LAYOUT_UNDEFINED));
    assert!(vk.create_image(dev, &ImageDesc { width: 0, ..desc }).is_err());
    assert!(vk.create_image(dev, &ImageDesc { format: 9999, ..desc }).is_err());
    assert!(vk.create_image(dev, &ImageDesc { usage: 0, ..desc }).is_err());
    let reqs = vk.image_memory_requirements(dev, img).unwrap();
    assert_eq!(reqs.size, 64);
    let mem = vk.allocate_memory_for(dev, reqs, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT).unwrap();
    vk.bind_image_memory(dev, img, mem, 0).unwrap();
    vk.map_memory(dev, mem, 0, VK_WHOLE_SIZE).unwrap();

    let pixels: Vec<u8> = (0..64u8).collect();
    // UNDEFINED is not a valid staging destination layout.
    assert!(vk.staging_upload_image(dev, img, &pixels, 0).unwrap_err().is_validation());
    // and readback is not allowed from UNDEFINED either
    assert!(vk.staging_readback_image(dev, img).unwrap_err().is_validation());

    let pool = vk.create_command_pool(dev, 0, VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT).unwrap();
    let cb = vk.allocate_command_buffers(dev, pool, VK_COMMAND_BUFFER_LEVEL_PRIMARY, 1).unwrap()[0];
    let barrier = |old: u32, new: u32| {
        vec![ImageBarrier::whole(
            img,
            old,
            new,
            VK_ACCESS_TRANSFER_WRITE_BIT,
            VK_ACCESS_TRANSFER_READ_BIT,
        )]
    };

    vk.begin_command_buffer(dev, cb, VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT).unwrap();
    vk.cmd_pipeline_barrier(
        dev,
        cb,
        VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
        VK_PIPELINE_STAGE_TRANSFER_BIT,
        0,
        &[],
        &[],
        &barrier(VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL),
    )
    .unwrap();
    vk.end_command_buffer(dev, cb).unwrap();
    assert_eq!(vk.image_layout(img), Some(VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL));

    // upload with a 20-byte row pitch (16 bytes of pixels + 4 bytes padding)
    let mut padded = Vec::new();
    for row in 0..4usize {
        padded.extend_from_slice(&pixels[row * 16..row * 16 + 16]);
        padded.extend_from_slice(&[0xEE; 4]);
    }
    // 75 bytes cannot cover 3 padded rows plus the 16-byte last row (76 bytes)
    assert!(vk.staging_upload_image(dev, img, &padded[..75], 20).is_err());
    vk.staging_upload_image(dev, img, &padded, 20).unwrap();
    // TRANSFER_DST_OPTIMAL cannot be read back until the image is transitioned
    assert!(vk.staging_readback_image(dev, img).unwrap_err().is_validation());

    vk.reset_command_buffer(dev, cb).unwrap();
    vk.begin_command_buffer(dev, cb, 0).unwrap();
    vk.cmd_pipeline_barrier(
        dev,
        cb,
        VK_PIPELINE_STAGE_TRANSFER_BIT,
        VK_PIPELINE_STAGE_TRANSFER_BIT,
        0,
        &[],
        &[],
        &barrier(VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL),
    )
    .unwrap();
    vk.end_command_buffer(dev, cb).unwrap();
    assert_eq!(vk.staging_readback_image(dev, img).unwrap(), pixels);
    assert!(vk.staging_upload_image(dev, img, &pixels, 0).is_err());

    vk.reset_command_buffer(dev, cb).unwrap();
    vk.begin_command_buffer(dev, cb, 0).unwrap();
    vk.cmd_pipeline_barrier(
        dev,
        cb,
        VK_PIPELINE_STAGE_TRANSFER_BIT,
        VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
        0,
        &[],
        &[],
        &barrier(VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL),
    )
    .unwrap();
    vk.end_command_buffer(dev, cb).unwrap();
    assert_eq!(vk.image_layout(img), Some(VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL));
    assert!(vk.staging_readback_image(dev, img).unwrap_err().is_validation());
    assert!(vk.staging_upload_image(dev, img, &pixels, 0).unwrap_err().is_validation());

    // a subresource range larger than the 1x1 image is rejected
    vk.reset_command_buffer(dev, cb).unwrap();
    vk.begin_command_buffer(dev, cb, 0).unwrap();
    let mut bad = ImageBarrier::whole(
        img,
        VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
        VK_IMAGE_LAYOUT_GENERAL,
        0,
        0,
    );
    bad.level_count = 2;
    let e = vk
        .cmd_pipeline_barrier(
            dev,
            cb,
            VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
            VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
            0,
            &[],
            &[],
            &[bad],
        )
        .unwrap_err();
    assert!(e.is_validation());
    vk.end_command_buffer(dev, cb).unwrap();
    assert_eq!(vk.barrier_count, 3);

    vk.unmap_memory(dev, mem).unwrap();
    let view = vk.create_image_view(dev, img, VK_FORMAT_R8G8B8A8_UNORM, VK_IMAGE_ASPECT_COLOR_BIT).unwrap();
    // an image referenced by a view cannot be destroyed
    assert!(vk.destroy_image(dev, img).is_err());
    vk.destroy_image_view(dev, view).unwrap();
    vk.destroy_image(dev, img).unwrap();
}

#[test]
fn software_command_buffer_state_machine() {
    let (mut vk, _phys, dev, queue) = soft_device();
    let pool = vk.create_command_pool(dev, 0, 0).unwrap();
    let cbs = vk.allocate_command_buffers(dev, pool, VK_COMMAND_BUFFER_LEVEL_PRIMARY, 2).unwrap();
    let (cb, cb2) = (cbs[0], cbs[1]);
    assert_eq!(vk.command_buffer_state(cb), Some(CommandBufferState::Initial));
    // without VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT an individual reset is invalid
    assert!(vk.reset_command_buffer(dev, cb).is_err());
    assert!(vk.end_command_buffer(dev, cb).is_err());

    vk.begin_command_buffer(dev, cb, VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT).unwrap();
    assert_eq!(vk.command_buffer_state(cb), Some(CommandBufferState::Recording));
    assert!(vk.begin_command_buffer(dev, cb, 0).is_err());
    // only one recording command buffer per pool at a time
    assert!(vk.begin_command_buffer(dev, cb2, 0).is_err());
    // allocation from a pool in the recording state is invalid
    assert!(vk.allocate_command_buffers(dev, pool, 0, 1).is_err());
    vk.end_command_buffer(dev, cb).unwrap();
    assert_eq!(vk.command_buffer_state(cb), Some(CommandBufferState::Executable));
    assert!(vk.begin_command_buffer(dev, cb, 0).is_err());
    assert!(vk.end_command_buffer(dev, cb).is_err());

    // submit without a fence: pending until the queue drains
    vk.queue_submit(
        dev,
        queue,
        &[SubmitInfo { command_buffers: vec![cb], ..Default::default() }],
        None,
    )
    .unwrap();
    assert_eq!(vk.command_buffer_state(cb), Some(CommandBufferState::Pending));
    assert!(vk
        .queue_submit(dev, queue, &[SubmitInfo { command_buffers: vec![cb], ..Default::default() }], None)
        .is_err());
    assert!(vk.destroy_command_pool(dev, pool).is_err());
    assert!(vk.free_command_buffers(dev, pool, &[cb]).is_err());
    vk.queue_wait_idle(dev, queue).unwrap();
    assert_eq!(vk.command_buffer_state(cb), Some(CommandBufferState::Executable));

    // pool reset returns every command buffer to Initial
    vk.reset_command_pool(dev, pool, 0).unwrap();
    assert_eq!(vk.command_buffer_state(cb), Some(CommandBufferState::Initial));
    assert_eq!(vk.command_buffer_state(cb2), Some(CommandBufferState::Initial));
    vk.begin_command_buffer(dev, cb, 0).unwrap();
    vk.end_command_buffer(dev, cb).unwrap();
    vk.free_command_buffers(dev, pool, &[cb]).unwrap();
    assert_eq!(vk.command_buffer_state(cb), None);
    vk.destroy_command_pool(dev, pool).unwrap();
    assert_eq!(vk.command_buffer_state(cb2), None);
    assert!(vk.allocate_command_buffers(dev, pool, 0, 1).is_err());
}

#[test]
fn software_fences_simultaneous_use_and_submit_validation() {
    let (mut vk, _phys, dev, queue) = soft_device();
    let pool = vk.create_command_pool(dev, 0, VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT).unwrap();
    let cb = vk.allocate_command_buffers(dev, pool, 0, 1).unwrap()[0];
    vk.begin_command_buffer(dev, cb, VK_COMMAND_BUFFER_USAGE_SIMULTANEOUS_USE_BIT).unwrap();
    vk.end_command_buffer(dev, cb).unwrap();

    let fence = vk.create_fence(dev, false).unwrap();
    assert_eq!(vk.fence_signaled(fence), Some(false));
    assert_eq!(vk.get_fence_status(dev, fence).unwrap_err().code, VK_NOT_READY);
    assert_eq!(vk.wait_for_fences(dev, &[fence], true, 0).unwrap_err().code, VK_TIMEOUT);

    vk.queue_submit(
        dev,
        queue,
        &[SubmitInfo { command_buffers: vec![cb], ..Default::default() }],
        Some(fence),
    )
    .unwrap();
    assert_eq!(vk.fence_signaled(fence), Some(true));
    assert_eq!(vk.command_buffer_state(cb), Some(CommandBufferState::Pending));
    assert!(vk.begin_command_buffer(dev, cb, 0).is_err());

    // SIMULTANEOUS_USE permits a second in-flight submission with its own fence
    let fence2 = vk.create_fence(dev, false).unwrap();
    vk.queue_submit(
        dev,
        queue,
        &[SubmitInfo { command_buffers: vec![cb], ..Default::default() }],
        Some(fence2),
    )
    .unwrap();
    // an already-signaled fence cannot be reused by another submit
    let e = vk
        .queue_submit(
            dev,
            queue,
            &[SubmitInfo { command_buffers: vec![cb], ..Default::default() }],
            Some(fence),
        )
        .unwrap_err();
    assert!(e.is_validation());

    // waiting on the fence completes the pending command buffer(s)
    vk.wait_for_fences(dev, &[fence2], true, 0).unwrap();
    assert_eq!(vk.command_buffer_state(cb), Some(CommandBufferState::Executable));
    vk.wait_for_fences(dev, &[fence, fence2], true, 0).unwrap();
    vk.reset_fences(dev, &[fence, fence2]).unwrap();
    assert_eq!(vk.fence_signaled(fence), Some(false));
    assert_eq!(vk.fence_signaled(fence2), Some(false));

    // re-record without SIMULTANEOUS_USE: a second in-flight submit is invalid
    vk.reset_command_buffer(dev, cb).unwrap();
    vk.begin_command_buffer(dev, cb, 0).unwrap();
    vk.end_command_buffer(dev, cb).unwrap();
    vk.queue_submit(
        dev,
        queue,
        &[SubmitInfo { command_buffers: vec![cb], ..Default::default() }],
        Some(fence),
    )
    .unwrap();
    let e = vk
        .queue_submit(dev, queue, &[SubmitInfo { command_buffers: vec![cb], ..Default::default() }], None)
        .unwrap_err();
    assert!(e.is_validation());
    assert!(vk.reset_command_buffer(dev, cb).is_err());
    vk.device_wait_idle(dev).unwrap();
    assert_eq!(vk.command_buffer_state(cb), Some(CommandBufferState::Executable));

    // submitting a command buffer that was never ended is invalid
    let cb2 = vk.allocate_command_buffers(dev, pool, 0, 1).unwrap()[0];
    let e = vk
        .queue_submit(dev, queue, &[SubmitInfo { command_buffers: vec![cb2], ..Default::default() }], None)
        .unwrap_err();
    assert!(e.is_validation());

    // a fence created signaled reports success immediately
    let f3 = vk.create_fence(dev, true).unwrap();
    vk.get_fence_status(dev, f3).unwrap();
    // unknown queue / device mismatches are rejected
    assert!(vk.queue_submit(dev, 0xBAD, &[], None).is_err());
    assert!(vk.device_wait_idle(0xBAD).is_err());

    vk.destroy_fence(dev, fence).unwrap();
    vk.destroy_fence(dev, fence2).unwrap();
    vk.destroy_fence(dev, f3).unwrap();
    assert!(vk.get_fence_status(dev, fence).is_err());
}

#[test]
fn software_semaphore_state_across_submits() {
    let (mut vk, _phys, dev, queue) = soft_device();
    let pool = vk.create_command_pool(dev, 0, 0).unwrap();
    let cb = vk.allocate_command_buffers(dev, pool, 0, 1).unwrap()[0];
    vk.begin_command_buffer(dev, cb, 0).unwrap();
    vk.end_command_buffer(dev, cb).unwrap();
    let sig = vk.create_semaphore(dev).unwrap();
    let wait = vk.create_semaphore(dev).unwrap();
    assert_eq!(vk.semaphore_signaled(sig), Some(false));

    // the waited semaphore is consumed; the signaled semaphore becomes signaled
    vk.queue_submit(
        dev,
        queue,
        &[SubmitInfo {
            wait_semaphores: vec![sig],
            wait_stage_masks: vec![VK_PIPELINE_STAGE_TRANSFER_BIT],
            command_buffers: vec![cb],
            signal_semaphores: vec![wait],
        }],
        None,
    )
    .unwrap();
    assert_eq!(vk.semaphore_signaled(sig), Some(false));
    assert_eq!(vk.semaphore_signaled(wait), Some(true));
    vk.queue_wait_idle(dev, queue).unwrap();

    // signaling an already-signaled semaphore is invalid
    let e = vk
        .queue_submit(
            dev,
            queue,
            &[SubmitInfo {
                command_buffers: vec![cb],
                signal_semaphores: vec![wait],
                ..Default::default()
            }],
            None,
        )
        .unwrap_err();
    assert!(e.is_validation());

    // waitSemaphoreCount must match the destination stage mask count
    let e = vk
        .queue_submit(
            dev,
            queue,
            &[SubmitInfo {
                wait_semaphores: vec![sig],
                wait_stage_masks: vec![],
                command_buffers: vec![cb],
                signal_semaphores: vec![],
            }],
            None,
        )
        .unwrap_err();
    assert!(e.is_validation());

    // a semaphore cannot be waited and signaled in the same submit
    let e = vk
        .queue_submit(
            dev,
            queue,
            &[SubmitInfo {
                wait_semaphores: vec![wait],
                wait_stage_masks: vec![VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT],
                command_buffers: vec![cb],
                signal_semaphores: vec![wait],
            }],
            None,
        )
        .unwrap_err();
    assert!(e.is_validation());
    assert_eq!(vk.semaphore_signaled(wait), Some(true));

    // zero wait stage masks are invalid and leave state untouched
    let e = vk
        .queue_submit(
            dev,
            queue,
            &[SubmitInfo {
                wait_semaphores: vec![wait],
                wait_stage_masks: vec![0],
                command_buffers: vec![cb],
                signal_semaphores: vec![],
            }],
            None,
        )
        .unwrap_err();
    assert!(e.is_validation());
    assert_eq!(vk.semaphore_signaled(wait), Some(true));

    vk.destroy_semaphore(dev, sig).unwrap();
    vk.destroy_semaphore(dev, wait).unwrap();
    assert_eq!(vk.semaphore_signaled(wait), None);
}

#[test]
fn software_pipeline_barrier_validation() {
    let (mut vk, _phys, dev, _q) = soft_device();
    let pool = vk.create_command_pool(dev, 0, 0).unwrap();
    let cb = vk.allocate_command_buffers(dev, pool, 0, 1).unwrap()[0];
    let buf = vk.create_buffer(dev, 128, VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT).unwrap();
    let img_desc = ImageDesc::rgba8(2, 2, VK_IMAGE_USAGE_TRANSFER_DST_BIT);
    let img = vk.create_image(dev, &img_desc).unwrap();

    // barriers can only be recorded while recording
    assert!(vk
        .cmd_pipeline_barrier(
            dev,
            cb,
            VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
            VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
            0,
            &[],
            &[],
            &[],
        )
        .is_err());
    vk.begin_command_buffer(dev, cb, 0).unwrap();

    let full = VK_PIPELINE_STAGE_TRANSFER_BIT;
    // zero stage masks
    assert!(vk.cmd_pipeline_barrier(dev, cb, 0, full, 0, &[], &[], &[]).is_err());
    assert!(vk.cmd_pipeline_barrier(dev, cb, full, 0, 0, &[], &[], &[]).is_err());
    // unknown dependency flags
    assert!(vk
        .cmd_pipeline_barrier(dev, cb, full, full, 0x8000_0000, &[], &[], &[])
        .is_err());
    // unknown buffer / image handles
    assert!(vk
        .cmd_pipeline_barrier(dev, cb, full, full, 0, &[], &[BufferBarrier::whole(0xBAD, 0, 0)], &[])
        .is_err());
    assert!(vk
        .cmd_pipeline_barrier(
            dev,
            cb,
            full,
            full,
            0,
            &[],
            &[],
            &[ImageBarrier::whole(0xBAD, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_GENERAL, 0, 0)],
        )
        .is_err());
    // out-of-bounds buffer range
    let mut bad = BufferBarrier::whole(buf, VK_ACCESS_TRANSFER_WRITE_BIT, VK_ACCESS_TRANSFER_READ_BIT);
    bad.offset = 64;
    bad.size = 128;
    assert!(vk.cmd_pipeline_barrier(dev, cb, full, full, 0, &[], &[bad], &[]).is_err());
    let mut zero_range = BufferBarrier::whole(buf, 0, 0);
    zero_range.size = 0;
    assert!(vk.cmd_pipeline_barrier(dev, cb, full, full, 0, &[], &[zero_range], &[]).is_err());
    // queue family indices must both be IGNORED or both valid
    let mut bad_qf = BufferBarrier::whole(buf, 0, 0);
    bad_qf.src_queue_family = 0;
    assert!(vk.cmd_pipeline_barrier(dev, cb, full, full, 0, &[], &[bad_qf], &[]).is_err());
    // invalid layout / aspect mask
    assert!(vk
        .cmd_pipeline_barrier(
            dev,
            cb,
            full,
            full,
            0,
            &[],
            &[],
            &[ImageBarrier::whole(img, 4242, VK_IMAGE_LAYOUT_GENERAL, 0, 0)],
        )
        .is_err());
    assert!(vk
        .cmd_pipeline_barrier(
            dev,
            cb,
            full,
            full,
            0,
            &[],
            &[],
            &[ImageBarrier::whole(img, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_GENERAL, 0, 0)],
        )
        .is_ok());
    let mut bad_aspect = ImageBarrier::whole(img, VK_IMAGE_LAYOUT_GENERAL, VK_IMAGE_LAYOUT_GENERAL, 0, 0);
    bad_aspect.aspect_mask = 0;
    assert!(vk.cmd_pipeline_barrier(dev, cb, full, full, 0, &[], &[], &[bad_aspect]).is_err());

    // a valid global + buffer + image barrier batch is accepted
    vk.cmd_pipeline_barrier(
        dev,
        cb,
        VK_PIPELINE_STAGE_TRANSFER_BIT,
        VK_PIPELINE_STAGE_VERTEX_INPUT_BIT,
        0,
        &[MemoryBarrier::new(
            VK_ACCESS_TRANSFER_WRITE_BIT,
            VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT,
        )],
        &[BufferBarrier::whole(
            buf,
            VK_ACCESS_TRANSFER_WRITE_BIT,
            VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT,
        )],
        &[ImageBarrier::whole(
            img,
            VK_IMAGE_LAYOUT_GENERAL,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            0,
            VK_ACCESS_SHADER_READ_BIT,
        )],
    )
    .unwrap();
    assert_eq!(vk.image_layout(img), Some(VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL));
    assert_eq!(vk.barrier_count, 2);
    vk.end_command_buffer(dev, cb).unwrap();
}

#[test]
fn software_descriptors_layouts_pools_and_updates() {
    let (mut vk, _phys, dev, _q) = soft_device();
    let bindings = [
        DescriptorBinding {
            binding: 0,
            descriptor_type: VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
            descriptor_count: 1,
            stage_flags: VK_SHADER_STAGE_VERTEX_BIT,
        },
        DescriptorBinding {
            binding: 1,
            descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            descriptor_count: 2,
            stage_flags: VK_SHADER_STAGE_FRAGMENT_BIT,
        },
    ];
    // layout validation
    assert!(vk.create_descriptor_set_layout(dev, &[bindings[0], bindings[0]]).is_err());
    assert!(vk
        .create_descriptor_set_layout(dev, &[DescriptorBinding { descriptor_count: 0, ..bindings[0] }])
        .is_err());
    assert!(vk
        .create_descriptor_set_layout(dev, &[DescriptorBinding { stage_flags: 0, ..bindings[0] }])
        .is_err());
    assert!(vk
        .create_descriptor_set_layout(
            dev,
            &[DescriptorBinding {
                binding: 3,
                descriptor_type: VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT,
                descriptor_count: 2,
                stage_flags: VK_SHADER_STAGE_FRAGMENT_BIT,
            }]
        )
        .is_err());
    assert!(validate_descriptor_bindings(&bindings).is_ok());
    let layout = vk.create_descriptor_set_layout(dev, &bindings).unwrap();

    let pool = vk
        .create_descriptor_pool(
            dev,
            &[
                (VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, 1),
                (VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 2),
            ],
            1,
            VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT,
        )
        .unwrap();
    // too many sets
    let e = vk.allocate_descriptor_sets(dev, pool, layout, 2).unwrap_err();
    assert_eq!(e.code, VK_ERROR_OUT_OF_POOL_MEMORY);
    assert_eq!(e.kind(), VkErrorKind::OutOfPoolMemory);
    let set = vk.allocate_descriptor_sets(dev, pool, layout, 1).unwrap()[0];
    // pool now has no sets or descriptors left
    let e = vk.allocate_descriptor_sets(dev, pool, layout, 1).unwrap_err();
    assert_eq!(e.code, VK_ERROR_OUT_OF_POOL_MEMORY);

    let buffer = vk.create_buffer(dev, 256, VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT).unwrap();
    let reqs = vk.buffer_memory_requirements(dev, buffer).unwrap();
    let mem = vk.allocate_memory_for(dev, reqs, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT).unwrap();
    vk.bind_buffer_memory(dev, buffer, mem, 0).unwrap();
    let sampler = vk.create_sampler(dev, &SamplerDesc::default()).unwrap();
    let image = vk.create_image(dev, &ImageDesc::rgba8(8, 8, VK_IMAGE_USAGE_SAMPLED_BIT)).unwrap();
    let view = vk.create_image_view(dev, image, VK_FORMAT_R8G8B8A8_UNORM, VK_IMAGE_ASPECT_COLOR_BIT).unwrap();

    let good_buffer = DescriptorWrite {
        set,
        binding: 0,
        array_element: 0,
        buffer: Some(buffer),
        offset: 0,
        range: 256,
        ..Default::default()
    };
    let good_image = DescriptorWrite {
        set,
        binding: 1,
        array_element: 1,
        sampler: Some(sampler),
        image: Some(view),
        image_layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
        ..Default::default()
    };

    // validation failures
    assert!(vk.update_descriptor_sets(dev, &[DescriptorWrite { array_element: 1, ..good_buffer }]).is_err());
    assert!(vk.update_descriptor_sets(dev, &[DescriptorWrite { binding: 7, ..good_buffer }]).is_err());
    assert!(vk.update_descriptor_sets(dev, &[DescriptorWrite { buffer: None, ..good_buffer }]).is_err());
    assert!(vk.update_descriptor_sets(dev, &[DescriptorWrite { offset: 128, range: 256, ..good_buffer }]).is_err());
    assert!(vk.update_descriptor_sets(dev, &[DescriptorWrite { range: 0, ..good_buffer }]).is_err());
    assert!(vk
        .update_descriptor_sets(dev, &[DescriptorWrite { image_layout: VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, ..good_image }])
        .is_err());
    assert!(vk.update_descriptor_sets(dev, &[DescriptorWrite { sampler: None, ..good_image }]).is_err());
    assert!(vk.update_descriptor_sets(dev, &[DescriptorWrite { image: None, ..good_image }]).is_err());
    assert!(vk.update_descriptor_sets(dev, &[DescriptorWrite { set: 0xBAD, ..good_buffer }]).is_err());
    // none of the failed updates were applied
    assert_eq!(vk.descriptor_binding_value(set, 0, 0), None);
    assert_eq!(vk.descriptor_binding_value(set, 1, 1), None);

    vk.update_descriptor_sets(dev, &[good_buffer, good_image]).unwrap();
    assert_eq!(vk.descriptor_binding_value(set, 0, 0).and_then(|w| w.buffer), Some(buffer));
    let stored = vk.descriptor_binding_value(set, 1, 1).unwrap();
    assert_eq!(stored.sampler, Some(sampler));
    assert_eq!(stored.image, Some(view));
    assert_eq!(stored.image_layout, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    assert_eq!(vk.descriptor_binding_value(set, 1, 0), None);

    // destroying a layout that is still in use fails
    assert!(vk.destroy_descriptor_set_layout(dev, layout).is_err());
    // freeing a set returns its descriptors to the pool
    vk.free_descriptor_sets(dev, pool, &[set]).unwrap();
    assert_eq!(vk.descriptor_binding_value(set, 0, 0), None);
    let set2 = vk.allocate_descriptor_sets(dev, pool, layout, 1).unwrap()[0];
    vk.update_descriptor_sets(dev, &[DescriptorWrite { set: set2, ..good_buffer }]).unwrap();
    // resetting the pool releases all sets and restores capacity
    vk.reset_descriptor_pool(dev, pool, 0).unwrap();
    assert_eq!(vk.descriptor_binding_value(set2, 0, 0), None);
    let set3 = vk.allocate_descriptor_sets(dev, pool, layout, 1).unwrap()[0];
    vk.free_descriptor_sets(dev, pool, &[set3]).unwrap();

    // a pool created without FREE_DESCRIPTOR_SET cannot free individual sets
    let pool2 = vk
        .create_descriptor_pool(
            dev,
            &[
                (VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, 2),
                (VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 4),
            ],
            2,
            0,
        )
        .unwrap();
    let sets4 = vk.allocate_descriptor_sets(dev, pool2, layout, 1).unwrap();
    assert!(vk.free_descriptor_sets(dev, pool2, &sets4).is_err());
    vk.destroy_descriptor_pool(dev, pool2).unwrap();
    vk.destroy_descriptor_pool(dev, pool).unwrap();
    // once every pool holding sets is destroyed the layout can be destroyed
    vk.destroy_descriptor_set_layout(dev, layout).unwrap();
}

#[test]
fn software_sampler_validation_and_lifecycle() {
    let (mut vk, _phys, dev, _q) = soft_device();
    assert!(validate_sampler(&SamplerDesc::default(), 16.0).is_ok());
    let sampler = vk.create_sampler(dev, &SamplerDesc::default()).unwrap();
    vk.destroy_sampler(dev, sampler).unwrap();

    let bad_filter = SamplerDesc { mag_filter: 7, ..Default::default() };
    assert!(validate_sampler(&bad_filter, 16.0).is_err());
    assert!(vk.create_sampler(dev, &bad_filter).unwrap_err().is_validation());

    // maxAnisotropy is ignored when anisotropyEnable is false
    let aniso_off = SamplerDesc { anisotropy_enable: false, max_anisotropy: 4.0, ..Default::default() };
    let off_handle = vk.create_sampler(dev, &aniso_off).unwrap();
    vk.destroy_sampler(dev, off_handle).unwrap();
    let aniso_ok = SamplerDesc { anisotropy_enable: true, max_anisotropy: 8.0, ..Default::default() };
    let s = vk.create_sampler(dev, &aniso_ok).unwrap();
    let aniso_too_high = SamplerDesc { anisotropy_enable: true, max_anisotropy: 64.0, ..Default::default() };
    assert!(vk.create_sampler(dev, &aniso_too_high).is_err());
    assert!(validate_sampler(&aniso_ok, 4.0).is_err());

    let bad_lod = SamplerDesc { min_lod: 8.0, max_lod: 4.0, ..Default::default() };
    assert!(vk.create_sampler(dev, &bad_lod).is_err());
    let zero_max_lod = SamplerDesc { max_lod: 0.0, ..Default::default() };
    assert!(vk.create_sampler(dev, &zero_max_lod).is_err());
    let bad_compare = SamplerDesc { compare_enable: true, compare_op: 99, ..Default::default() };
    assert!(vk.create_sampler(dev, &bad_compare).is_err());
    let valid_compare = SamplerDesc { compare_enable: true, compare_op: VK_COMPARE_OP_LESS_OR_EQUAL, ..Default::default() };
    assert!(vk.create_sampler(dev, &valid_compare).is_ok());
    let bad_border = SamplerDesc { border_color: 42, ..Default::default() };
    assert!(vk.create_sampler(dev, &bad_border).is_err());

    let unnormalized = SamplerDesc { unnormalized_coordinates: true, ..Default::default() };
    assert!(vk.create_sampler(dev, &unnormalized).is_err());
    let unnormalized_ok = SamplerDesc {
        unnormalized_coordinates: true,
        mag_filter: VK_FILTER_NEAREST,
        min_filter: VK_FILTER_NEAREST,
        mipmap_mode: VK_SAMPLER_MIPMAP_MODE_NEAREST,
        address_mode_u: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        address_mode_v: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        address_mode_w: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        ..Default::default()
    };
    vk.create_sampler(dev, &unnormalized_ok).unwrap();
    vk.destroy_sampler(dev, s).unwrap();
    assert!(vk.destroy_sampler(dev, s).is_ok());
}

#[test]
fn software_destroy_device_purges_resources() {
    let (mut vk, phys, dev, _q) = soft_device();
    let buf = vk.create_buffer(dev, 64, VK_BUFFER_USAGE_TRANSFER_SRC_BIT).unwrap();
    let fence = vk.create_fence(dev, true).unwrap();
    let sem = vk.create_semaphore(dev).unwrap();
    let sampler = vk.create_sampler(dev, &SamplerDesc::default()).unwrap();
    let other = vk.create_device(phys, &[0]).unwrap();
    let other_buf = vk.create_buffer(other, 64, VK_BUFFER_USAGE_TRANSFER_SRC_BIT).unwrap();
    vk.destroy_device(dev).unwrap();
    assert!(vk.create_buffer(dev, 64, VK_BUFFER_USAGE_TRANSFER_SRC_BIT).is_err());
    assert!(vk.buffer_memory_requirements(dev, buf).is_err());
    assert_eq!(vk.fence_signaled(fence), None);
    assert_eq!(vk.semaphore_signaled(sem), None);
    assert!(vk.destroy_sampler(dev, sampler).is_err());
    // resources of the other device are untouched
    assert_eq!(vk.buffer_memory_requirements(other, other_buf).unwrap().size, 64);
    vk.destroy_device(other).unwrap();
}
