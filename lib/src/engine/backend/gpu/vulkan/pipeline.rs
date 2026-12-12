//! The 05A graphics pipeline: one render pass over an
//! `R8G8B8A8_UNORM` target and one pipeline drawing
//! SDF-rounded, vertically graded quads (the GPU form of
//! `FillRoundedRect`). Shaders are ours (`shaders/rect.*`),
//! compiled offline with `glslc` and committed as SPIR-V;
//! see the comments in the shader sources for the exact
//! regeneration commands. No runtime shader compiler.

#![allow(dead_code)]

use std::ptr;

use super::ffi::*;
use super::instance::VulkanContext;
use super::loader::{GpuResult, check};

/// Per-rect data travels as vertex attributes, not push
/// constants. Root cause audit (05B): the 05A FFI used the
/// pre-1.4 `vkCmdPushConstants` signature; since Vulkan 1.4
/// the entry point takes the pipeline layout as its second
/// argument (`vulkan_core.h` PFN_vkCmdPushConstants), and
/// calling the old form segfaults inside the ICD — verified
/// with a minimal Rust probe and a C reference probe built
/// against the official headers (the C version with the
/// current signature runs fine on RADV and llvmpipe).
/// Attributes remain the portable choice across loader
/// versions; push constants can return behind a
/// loader-version check in a later phase.
pub(crate) struct GpuPipeline {
    pub(crate) render_pass: VkRenderPass,
    pub(crate) layout: VkPipelineLayout,
    pub(crate) pipeline: VkPipeline,
    device: VkDevice,
    fns: Option<PipeFns>,
}

#[derive(Clone, Copy)]
struct PipeFns {
    destroy_render_pass: Option<super::loader::PFN_vkDestroyRenderPass>,
    destroy_layout: Option<super::loader::PFN_vkDestroyPipelineLayout>,
    destroy_pipeline: Option<super::loader::PFN_vkDestroyPipeline>,
}

const VERT_SPIRV: &[u8] = include_bytes!("../shaders/rect.vert.spv");
const FRAG_SPIRV: &[u8] = include_bytes!("../shaders/rect.frag.spv");

fn shader_module(
    ctx: &VulkanContext,
    spirv: &[u8],
    what: &'static str,
) -> GpuResult<VkShaderModule> {
    // SAFETY: spirv is our committed glslc output; its length
    // is a multiple of 4 and the words are read as u32s.
    unsafe {
        let create = ctx
            .lib
            .dev(&ctx.lib.create_shader_module, "vkCreateShaderModule")?;
        debug_assert_eq!(spirv.len() % 4, 0, "SPIR-V is word-aligned");
        let words: Vec<u32> = spirv
            .chunks(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        let info = VkShaderModuleCreateInfo {
            s_type: VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            code_size: spirv.len(),
            p_code: words.as_ptr(),
        };
        let mut module: VkShaderModule = VK_NULL_HANDLE;
        check(create(ctx.device, &info, ptr::null(), &mut module), what)?;
        Ok(module)
    }
}

impl GpuPipeline {
    pub(crate) fn create(ctx: &VulkanContext, format: u32) -> GpuResult<Self> {
        // SAFETY: all create-infos are fully initialized
        // stack values referencing live locals for the call
        // duration; shader modules are destroyed right after
        // pipeline creation (legal once the pipeline exists).
        unsafe {
            let lib = &ctx.lib;
            let attachment = VkAttachmentDescription {
                flags: 0,
                format,
                samples: VK_SAMPLE_COUNT_1_BIT,
                load_op: VK_ATTACHMENT_LOAD_OP_CLEAR,
                store_op: VK_ATTACHMENT_STORE_OP_STORE,
                stencil_load_op: 0,
                stencil_store_op: 0,
                initial_layout: VK_IMAGE_LAYOUT_UNDEFINED,
                final_layout: VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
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
            const COLOR_WRITE: VkFlags = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
            const COLOR_READ: VkFlags = 0x0000_0080;
            let dependency_in = VkSubpassDependency {
                src_subpass: VK_SUBPASS_EXTERNAL,
                dst_subpass: 0,
                src_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                dst_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                src_access_mask: 0,
                dst_access_mask: COLOR_READ | COLOR_WRITE,
                dependency_flags: 0,
            };
            let dependency_out = VkSubpassDependency {
                src_subpass: 0,
                dst_subpass: VK_SUBPASS_EXTERNAL,
                src_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                dst_stage_mask: VK_PIPELINE_STAGE_TRANSFER_BIT,
                src_access_mask: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                dst_access_mask: VK_ACCESS_TRANSFER_READ_BIT,
                dependency_flags: 0,
            };
            let dependencies = [dependency_in, dependency_out];
            let render_pass_info = VkRenderPassCreateInfo {
                s_type: VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                attachment_count: 1,
                p_attachments: &attachment,
                subpass_count: 1,
                p_subpasses: &subpass,
                dependency_count: dependencies.len() as u32,
                p_dependencies: dependencies.as_ptr(),
            };
            let mut render_pass: VkRenderPass = VK_NULL_HANDLE;
            let create_rp = lib.dev(&lib.create_render_pass, "vkCreateRenderPass")?;
            check(
                create_rp(ctx.device, &render_pass_info, ptr::null(), &mut render_pass),
                "vkCreateRenderPass",
            )?;

            let map_err_cleanup = |error: super::loader::GpuError| {
                if let Some(destroy) = lib.destroy_render_pass {
                    destroy(ctx.device, render_pass, ptr::null());
                }
                error
            };

            let vert = match shader_module(ctx, VERT_SPIRV, "vkCreateShaderModule(vert)") {
                Ok(module) => module,
                Err(error) => return Err(map_err_cleanup(error)),
            };
            let frag = match shader_module(ctx, FRAG_SPIRV, "vkCreateShaderModule(frag)") {
                Ok(module) => module,
                Err(error) => {
                    if let Some(destroy) = lib.destroy_shader_module {
                        destroy(ctx.device, vert, ptr::null());
                    }
                    return Err(map_err_cleanup(error));
                }
            };

            let layout_info = VkPipelineLayoutCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                set_layout_count: 0,
                p_set_layouts: ptr::null(),
                push_constant_range_count: 0,
                p_push_constant_ranges: ptr::null(),
            };
            let mut layout: VkPipelineLayout = VK_NULL_HANDLE;
            let create_layout = lib.dev(&lib.create_pipeline_layout, "vkCreatePipelineLayout")?;
            if let Err(error) = check(
                create_layout(ctx.device, &layout_info, ptr::null(), &mut layout),
                "vkCreatePipelineLayout",
            ) {
                if let Some(destroy) = lib.destroy_shader_module {
                    destroy(ctx.device, vert, ptr::null());
                    destroy(ctx.device, frag, ptr::null());
                }
                return Err(map_err_cleanup(error));
            }

            let vert_name = std::ffi::CString::new("main").unwrap();
            let vert_name_ptr = vert_name.as_ptr();
            let stages = [
                VkPipelineShaderStageCreateInfo {
                    s_type: VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
                    p_next: ptr::null(),
                    flags: 0,
                    stage: VK_SHADER_STAGE_VERTEX_BIT,
                    module: vert,
                    p_name: vert_name_ptr,
                    p_specialization_info: ptr::null(),
                },
                VkPipelineShaderStageCreateInfo {
                    s_type: VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
                    p_next: ptr::null(),
                    flags: 0,
                    stage: VK_SHADER_STAGE_FRAGMENT_BIT,
                    module: frag,
                    p_name: vert_name_ptr,
                    p_specialization_info: ptr::null(),
                },
            ];
            let binding = VkVertexInputBindingDescription {
                binding: 0,
                stride: 264,
                input_rate: VK_VERTEX_INPUT_RATE_VERTEX,
            };
            let attribute =
                |location: u32, format: u32, offset: u32| VkVertexInputAttributeDescription {
                    location,
                    binding: 0,
                    format,
                    offset,
                };
            let attributes = [
                attribute(0, VK_FORMAT_R32G32_SFLOAT, 0),          // NDC pos
                attribute(1, VK_FORMAT_R32G32_SFLOAT, 8),          // logical pos
                attribute(2, VK_FORMAT_R32G32_SFLOAT, 16),         // rect min
                attribute(3, VK_FORMAT_R32G32_SFLOAT, 24),         // rect size
                attribute(4, VK_FORMAT_R32_SFLOAT, 32),            // radius
                attribute(5, VK_FORMAT_R32G32B32A32_SFLOAT, 36),   // top color
                attribute(6, VK_FORMAT_R32G32B32A32_SFLOAT, 52),   // bottom color
                attribute(7, VK_FORMAT_R32G32_SFLOAT, 68),         // gradient from
                attribute(8, VK_FORMAT_R32G32_SFLOAT, 76),         // gradient to
                attribute(9, VK_FORMAT_R32G32_SFLOAT, 84),         // radial center
                attribute(10, VK_FORMAT_R32_SFLOAT, 92),           // radial radius
                attribute(11, VK_FORMAT_R32_SFLOAT, 96),           // gradient kind
                attribute(12, VK_FORMAT_R32G32B32A32_SFLOAT, 100), // stop 0 premult
                attribute(13, VK_FORMAT_R32G32B32A32_SFLOAT, 116), // stop 1
                attribute(14, VK_FORMAT_R32G32B32A32_SFLOAT, 132), // stop 2
                attribute(15, VK_FORMAT_R32G32B32A32_SFLOAT, 148), // stop 3
                attribute(16, VK_FORMAT_R32G32B32A32_SFLOAT, 164), // stop 4
                attribute(17, VK_FORMAT_R32G32B32A32_SFLOAT, 180), // stop 5
                attribute(18, VK_FORMAT_R32G32B32A32_SFLOAT, 196), // stop 6
                attribute(19, VK_FORMAT_R32G32B32A32_SFLOAT, 212), // stop 7
                attribute(20, VK_FORMAT_R32G32B32A32_SFLOAT, 228), // stop positions 0-3
                attribute(21, VK_FORMAT_R32G32B32A32_SFLOAT, 244), // stop positions 4-7
                attribute(22, VK_FORMAT_R32_SFLOAT, 260),          // stop count
            ];
            let vertex_input = VkPipelineVertexInputStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                vertex_binding_description_count: 1,
                p_vertex_binding_descriptions: &binding,
                vertex_attribute_description_count: attributes.len() as u32,
                p_vertex_attribute_descriptions: attributes.as_ptr(),
            };
            let input_assembly = VkPipelineInputAssemblyStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                topology: VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST,
                primitive_restart_enable: VK_FALSE,
            };
            let viewport_state = VkPipelineViewportStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                viewport_count: 1,
                p_viewports: ptr::null(),
                scissor_count: 1,
                p_scissors: ptr::null(),
            };
            let rasterization = VkPipelineRasterizationStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                depth_clamp_enable: VK_FALSE,
                rasterizer_discard_enable: VK_FALSE,
                polygon_mode: VK_POLYGON_MODE_FILL,
                cull_mode: VK_CULL_MODE_NONE,
                front_face: VK_FRONT_FACE_COUNTER_CLOCKWISE,
                depth_bias_enable: VK_FALSE,
                depth_bias_constant_factor: 0.0,
                depth_bias_clamp: 0.0,
                depth_bias_slope_factor: 0.0,
                line_width: 1.0,
            };
            let multisample = VkPipelineMultisampleStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                rasterization_samples: VK_SAMPLE_COUNT_1_BIT,
                sample_shading_enable: VK_FALSE,
                min_sample_shading: 1.0,
                p_sample_mask: ptr::null(),
                alpha_to_coverage_enable: VK_FALSE,
                alpha_to_one_enable: VK_FALSE,
            };
            let blend_attachment = VkPipelineColorBlendAttachmentState {
                blend_enable: VK_TRUE,
                src_color_blend_factor: VK_BLEND_FACTOR_SRC_ALPHA,
                dst_color_blend_factor: VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
                color_blend_op: VK_BLEND_OP_ADD,
                src_alpha_blend_factor: VK_BLEND_FACTOR_ONE,
                dst_alpha_blend_factor: VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
                alpha_blend_op: VK_BLEND_OP_ADD,
                color_write_mask: VK_COLOR_COMPONENT_RED_BIT
                    | VK_COLOR_COMPONENT_GREEN_BIT
                    | VK_COLOR_COMPONENT_BLUE_BIT
                    | VK_COLOR_COMPONENT_ALPHA_BIT,
            };
            let color_blend = VkPipelineColorBlendStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                logic_op_enable: VK_FALSE,
                logic_op: 0,
                attachment_count: 1,
                p_attachments: &blend_attachment,
                blend_constants: [0.0; 4],
            };
            let dynamic_states = [VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR];
            let dynamic_state = VkPipelineDynamicStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                dynamic_state_count: dynamic_states.len() as u32,
                p_dynamic_states: dynamic_states.as_ptr(),
            };
            let pipeline_info = VkGraphicsPipelineCreateInfo {
                s_type: VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                stage_count: stages.len() as u32,
                p_stages: stages.as_ptr(),
                p_vertex_input_state: &vertex_input,
                p_input_assembly_state: &input_assembly,
                p_tessellation_state: ptr::null(),
                p_viewport_state: &viewport_state,
                p_rasterization_state: &rasterization,
                p_multisample_state: &multisample,
                p_depth_stencil_state: ptr::null(),
                p_color_blend_state: &color_blend,
                p_dynamic_state: &dynamic_state,
                layout,
                render_pass,
                subpass: 0,
                base_pipeline_handle: VK_NULL_HANDLE,
                base_pipeline_index: -1,
            };
            let mut pipeline: VkPipeline = VK_NULL_HANDLE;
            let create_pipelines =
                lib.dev(&lib.create_graphics_pipelines, "vkCreateGraphicsPipelines")?;
            let created = create_pipelines(
                ctx.device,
                VK_NULL_HANDLE,
                1,
                &pipeline_info,
                ptr::null(),
                &mut pipeline,
            );
            // Shader modules are no longer needed either way.
            if let Some(destroy) = lib.destroy_shader_module {
                destroy(ctx.device, vert, ptr::null());
                destroy(ctx.device, frag, ptr::null());
            }
            if created != VK_SUCCESS {
                if let Some(destroy) = lib.destroy_pipeline_layout {
                    destroy(ctx.device, layout, ptr::null());
                }
                return Err(map_err_cleanup(super::loader::GpuError::Vk(
                    created,
                    "vkCreateGraphicsPipelines",
                )));
            }

            Ok(Self {
                render_pass,
                layout,
                pipeline,
                device: ctx.device,
                fns: Some(PipeFns {
                    destroy_render_pass: lib.destroy_render_pass,
                    destroy_layout: lib.destroy_pipeline_layout,
                    destroy_pipeline: lib.destroy_pipeline,
                }),
            })
        }
    }
}

impl Drop for GpuPipeline {
    fn drop(&mut self) {
        // SAFETY: device idled before drop (backend contract).
        unsafe {
            if let Some(fns) = self.fns.take() {
                if !self.pipeline.is_null() {
                    if let Some(destroy) = fns.destroy_pipeline {
                        destroy(self.device, self.pipeline, ptr::null());
                    }
                    self.pipeline = VK_NULL_HANDLE;
                }
                if !self.layout.is_null() {
                    if let Some(destroy) = fns.destroy_layout {
                        destroy(self.device, self.layout, ptr::null());
                    }
                    self.layout = VK_NULL_HANDLE;
                }
                if !self.render_pass.is_null() {
                    if let Some(destroy) = fns.destroy_render_pass {
                        destroy(self.device, self.render_pass, ptr::null());
                    }
                    self.render_pass = VK_NULL_HANDLE;
                }
            }
        }
    }
}

const IMAGE_VERT_SPIRV: &[u8] = include_bytes!("../shaders/image.vert.spv");
const IMAGE_FRAG_SPIRV: &[u8] = include_bytes!("../shaders/image.frag.spv");

/// Texture pipeline (images): own layout with one combined
/// image-sampler set, shared render pass format with the
/// rect pipeline. The render pass is borrowed (owned by the
/// rect GpuPipeline), never destroyed here.
pub(crate) struct GpuImagePipeline {
    pub(crate) pipeline: VkPipeline,
    pub(crate) layout: VkPipelineLayout,
    pub(crate) set_layout: VkDescriptorSetLayout,
    device: VkDevice,
    fns: Option<ImagePipeFns>,
}

#[derive(Clone, Copy)]
struct ImagePipeFns {
    destroy_pipeline: Option<super::loader::PFN_vkDestroyPipeline>,
    destroy_layout: Option<super::loader::PFN_vkDestroyPipelineLayout>,
    destroy_set_layout: Option<super::loader::PFN_vkDestroyDescriptorSetLayout>,
}

impl GpuImagePipeline {
    pub(crate) fn create(ctx: &VulkanContext, render_pass: VkRenderPass) -> GpuResult<Self> {
        // SAFETY: stack create-infos; modules destroyed after
        // pipeline creation; partial failures unwind in order.
        unsafe {
            let lib = &ctx.lib;
            let binding = VkDescriptorSetLayoutBinding {
                binding: 0,
                descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
                descriptor_count: 1,
                stage_flags: VK_SHADER_STAGE_FRAGMENT_BIT,
                p_immutable_samplers: ptr::null(),
            };
            let set_layout_info = VkDescriptorSetLayoutCreateInfo {
                s_type: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                binding_count: 1,
                p_bindings: &binding,
            };
            let mut set_layout: VkDescriptorSetLayout = VK_NULL_HANDLE;
            let create_set_layout = lib.dev(
                &lib.create_descriptor_set_layout,
                "vkCreateDescriptorSetLayout",
            )?;
            check(
                create_set_layout(ctx.device, &set_layout_info, ptr::null(), &mut set_layout),
                "vkCreateDescriptorSetLayout",
            )?;
            let vert = shader_module(ctx, IMAGE_VERT_SPIRV, "vkCreateShaderModule(image.vert)")?;
            let frag =
                match shader_module(ctx, IMAGE_FRAG_SPIRV, "vkCreateShaderModule(image.frag)") {
                    Ok(module) => module,
                    Err(error) => {
                        if let Some(destroy) = lib.destroy_descriptor_set_layout {
                            destroy(ctx.device, set_layout, ptr::null());
                        }
                        if let Some(destroy) = lib.destroy_shader_module {
                            destroy(ctx.device, vert, ptr::null());
                        }
                        return Err(error);
                    }
                };
            let layout_info = VkPipelineLayoutCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                set_layout_count: 1,
                p_set_layouts: &set_layout,
                push_constant_range_count: 0,
                p_push_constant_ranges: ptr::null(),
            };
            let mut layout: VkPipelineLayout = VK_NULL_HANDLE;
            let create_layout = lib.dev(&lib.create_pipeline_layout, "vkCreatePipelineLayout")?;
            let layout_result = check(
                create_layout(ctx.device, &layout_info, ptr::null(), &mut layout),
                "vkCreatePipelineLayout(image)",
            );
            if let Err(error) = layout_result {
                if let Some(destroy) = lib.destroy_shader_module {
                    destroy(ctx.device, vert, ptr::null());
                    destroy(ctx.device, frag, ptr::null());
                }
                if let Some(destroy) = lib.destroy_descriptor_set_layout {
                    destroy(ctx.device, set_layout, ptr::null());
                }
                return Err(error);
            }

            let entry = c"main".as_ptr();
            let stages = [
                VkPipelineShaderStageCreateInfo {
                    s_type: VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
                    p_next: ptr::null(),
                    flags: 0,
                    stage: VK_SHADER_STAGE_VERTEX_BIT,
                    module: vert,
                    p_name: entry,
                    p_specialization_info: ptr::null(),
                },
                VkPipelineShaderStageCreateInfo {
                    s_type: VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
                    p_next: ptr::null(),
                    flags: 0,
                    stage: VK_SHADER_STAGE_FRAGMENT_BIT,
                    module: frag,
                    p_name: entry,
                    p_specialization_info: ptr::null(),
                },
            ];
            let binding_desc = VkVertexInputBindingDescription {
                binding: 0,
                stride: 48,
                input_rate: VK_VERTEX_INPUT_RATE_VERTEX,
            };
            let attribute =
                |location: u32, format: u32, offset: u32| VkVertexInputAttributeDescription {
                    location,
                    binding: 0,
                    format,
                    offset,
                };
            let attributes = [
                attribute(0, VK_FORMAT_R32G32_SFLOAT, 0),
                attribute(1, VK_FORMAT_R32G32_SFLOAT, 8),
                attribute(2, VK_FORMAT_R32G32_SFLOAT, 16),
                attribute(3, VK_FORMAT_R32G32_SFLOAT, 24),
                attribute(4, VK_FORMAT_R32_SFLOAT, 32),
                attribute(5, VK_FORMAT_R32G32_SFLOAT, 36),
                attribute(6, VK_FORMAT_R32G32_SFLOAT, 44),
            ];
            let vertex_input = VkPipelineVertexInputStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                vertex_binding_description_count: 1,
                p_vertex_binding_descriptions: &binding_desc,
                vertex_attribute_description_count: attributes.len() as u32,
                p_vertex_attribute_descriptions: attributes.as_ptr(),
            };
            let input_assembly = VkPipelineInputAssemblyStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                topology: VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST,
                primitive_restart_enable: VK_FALSE,
            };
            let viewport_state = VkPipelineViewportStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                viewport_count: 1,
                p_viewports: ptr::null(),
                scissor_count: 1,
                p_scissors: ptr::null(),
            };
            let rasterization = VkPipelineRasterizationStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                depth_clamp_enable: VK_FALSE,
                rasterizer_discard_enable: VK_FALSE,
                polygon_mode: VK_POLYGON_MODE_FILL,
                cull_mode: VK_CULL_MODE_NONE,
                front_face: VK_FRONT_FACE_COUNTER_CLOCKWISE,
                depth_bias_enable: VK_FALSE,
                depth_bias_constant_factor: 0.0,
                depth_bias_clamp: 0.0,
                depth_bias_slope_factor: 0.0,
                line_width: 1.0,
            };
            let multisample = VkPipelineMultisampleStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                rasterization_samples: VK_SAMPLE_COUNT_1_BIT,
                sample_shading_enable: VK_FALSE,
                min_sample_shading: 1.0,
                p_sample_mask: ptr::null(),
                alpha_to_coverage_enable: VK_FALSE,
                alpha_to_one_enable: VK_FALSE,
            };
            let blend_attachment = VkPipelineColorBlendAttachmentState {
                blend_enable: VK_TRUE,
                src_color_blend_factor: VK_BLEND_FACTOR_SRC_ALPHA,
                dst_color_blend_factor: VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
                color_blend_op: VK_BLEND_OP_ADD,
                src_alpha_blend_factor: VK_BLEND_FACTOR_ONE,
                dst_alpha_blend_factor: VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
                alpha_blend_op: VK_BLEND_OP_ADD,
                color_write_mask: VK_COLOR_COMPONENT_RED_BIT
                    | VK_COLOR_COMPONENT_GREEN_BIT
                    | VK_COLOR_COMPONENT_BLUE_BIT
                    | VK_COLOR_COMPONENT_ALPHA_BIT,
            };
            let color_blend = VkPipelineColorBlendStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                logic_op_enable: VK_FALSE,
                logic_op: 0,
                attachment_count: 1,
                p_attachments: &blend_attachment,
                blend_constants: [0.0; 4],
            };
            let dynamic_states = [VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR];
            let dynamic_state = VkPipelineDynamicStateCreateInfo {
                s_type: VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                dynamic_state_count: dynamic_states.len() as u32,
                p_dynamic_states: dynamic_states.as_ptr(),
            };
            let pipeline_info = VkGraphicsPipelineCreateInfo {
                s_type: VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                stage_count: stages.len() as u32,
                p_stages: stages.as_ptr(),
                p_vertex_input_state: &vertex_input,
                p_input_assembly_state: &input_assembly,
                p_tessellation_state: ptr::null(),
                p_viewport_state: &viewport_state,
                p_rasterization_state: &rasterization,
                p_multisample_state: &multisample,
                p_depth_stencil_state: ptr::null(),
                p_color_blend_state: &color_blend,
                p_dynamic_state: &dynamic_state,
                layout,
                render_pass,
                subpass: 0,
                base_pipeline_handle: VK_NULL_HANDLE,
                base_pipeline_index: -1,
            };
            let mut pipeline: VkPipeline = VK_NULL_HANDLE;
            let create_pipelines =
                lib.dev(&lib.create_graphics_pipelines, "vkCreateGraphicsPipelines")?;
            let created = create_pipelines(
                ctx.device,
                VK_NULL_HANDLE,
                1,
                &pipeline_info,
                ptr::null(),
                &mut pipeline,
            );
            if let Some(destroy) = lib.destroy_shader_module {
                destroy(ctx.device, vert, ptr::null());
                destroy(ctx.device, frag, ptr::null());
            }
            if created != VK_SUCCESS {
                if let Some(destroy) = lib.destroy_pipeline_layout {
                    destroy(ctx.device, layout, ptr::null());
                }
                if let Some(destroy) = lib.destroy_descriptor_set_layout {
                    destroy(ctx.device, set_layout, ptr::null());
                }
                return Err(super::loader::GpuError::Vk(
                    created,
                    "vkCreateGraphicsPipelines(image)",
                ));
            }
            Ok(Self {
                pipeline,
                layout,
                set_layout,
                device: ctx.device,
                fns: Some(ImagePipeFns {
                    destroy_pipeline: lib.destroy_pipeline,
                    destroy_layout: lib.destroy_pipeline_layout,
                    destroy_set_layout: lib.destroy_descriptor_set_layout,
                }),
            })
        }
    }
}

impl Drop for GpuImagePipeline {
    fn drop(&mut self) {
        // SAFETY: device idled before drop (backend contract).
        // The render pass is borrowed and intentionally not
        // destroyed here.
        unsafe {
            if let Some(fns) = self.fns.take() {
                if !self.pipeline.is_null() {
                    if let Some(destroy) = fns.destroy_pipeline {
                        destroy(self.device, self.pipeline, ptr::null());
                    }
                    self.pipeline = VK_NULL_HANDLE;
                }
                if !self.layout.is_null() {
                    if let Some(destroy) = fns.destroy_layout {
                        destroy(self.device, self.layout, ptr::null());
                    }
                    self.layout = VK_NULL_HANDLE;
                }
                if !self.set_layout.is_null() {
                    if let Some(destroy) = fns.destroy_set_layout {
                        destroy(self.device, self.set_layout, ptr::null());
                    }
                    self.set_layout = VK_NULL_HANDLE;
                }
            }
        }
    }
}

/// Creates a framebuffer for the current color target.
pub(crate) fn create_framebuffer(
    ctx: &VulkanContext,
    render_pass: VkRenderPass,
    view: VkImageView,
    width: u32,
    height: u32,
) -> GpuResult<VkFramebuffer> {
    // SAFETY: view belongs to `render_pass`-compatible image.
    unsafe {
        let create = ctx
            .lib
            .dev(&ctx.lib.create_framebuffer, "vkCreateFramebuffer")?;
        let info = VkFramebufferCreateInfo {
            s_type: VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            render_pass,
            attachment_count: 1,
            p_attachments: &view,
            width,
            height,
            layers: 1,
        };
        let mut framebuffer: VkFramebuffer = VK_NULL_HANDLE;
        check(
            create(ctx.device, &info, ptr::null(), &mut framebuffer),
            "vkCreateFramebuffer",
        )?;
        Ok(framebuffer)
    }
}
