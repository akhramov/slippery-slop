/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! The functions of media/ffvpx by their names. Elsewhere it is two shared libraries, in which Firefox
//! looks them up while it runs. NSPR does the same with a table, for libraries that are linked in.

use std::ffi::{c_char, c_void};

/// NSPR's PRStaticLinkTable
#[repr(C)]
pub struct Entry {
    name: *const c_char,
    function: *const c_void,
}

// SAFETY: what it points to never changes.
unsafe impl Sync for Entry {}

macro_rules! table {
    ($($name:ident,)*) => {
        mod c {
            // Only their addresses are used, so it does not matter what they take.
            extern "C" {
                $(pub fn $name();)*
            }
        }
        static TABLE: &[Entry] = &[
            $(Entry { name: concat!(stringify!($name), "\0").as_ptr().cast(), function: c::$name as *const c_void },)*
            Entry { name: std::ptr::null(), function: std::ptr::null() },
        ];
    };
}

table! {
    av_buffer_create,
    av_buffer_get_opaque,
    av_buffer_ref,
    av_buffer_unref,
    av_channel_layout_copy,
    av_channel_layout_default,
    av_channel_layout_from_mask,
    av_codec_is_decoder,
    av_codec_is_encoder,
    av_codec_iterate,
    av_dict_free,
    av_dict_set,
    av_frame_alloc,
    av_frame_clone,
    av_frame_free,
    av_frame_get_buffer,
    av_frame_make_writable,
    av_frame_unref,
    av_freep,
    av_get_pix_fmt_string,
    av_get_sample_fmt_name,
    av_hwdevice_ctx_alloc,
    av_hwdevice_ctx_create_derived,
    av_hwdevice_ctx_init,
    av_hwdevice_get_hwframe_constraints,
    av_hwdevice_get_type_name,
    av_hwdevice_hwconfig_alloc,
    av_hwframe_constraints_free,
    av_hwframe_ctx_alloc,
    av_hwframe_ctx_init,
    av_hwframe_transfer_get_formats,
    av_image_check_size,
    av_image_get_buffer_size,
    av_init_packet,
    av_log_set_callback,
    av_log_set_level,
    av_malloc,
    av_mallocz,
    av_opt_set,
    av_opt_set_double,
    av_opt_set_int,
    av_packet_alloc,
    av_packet_free,
    av_packet_unref,
    av_parser_close,
    av_parser_init,
    av_parser_parse2,
    av_strerror,
    av_tx_init,
    av_tx_uninit,
    avcodec_align_dimensions,
    avcodec_alloc_context3,
    avcodec_default_get_buffer2,
    avcodec_descriptor_get,
    avcodec_find_decoder,
    avcodec_find_decoder_by_name,
    avcodec_find_encoder,
    avcodec_find_encoder_by_name,
    avcodec_flush_buffers,
    avcodec_free_context,
    avcodec_get_hw_config,
    avcodec_get_name,
    avcodec_open2,
    avcodec_receive_frame,
    avcodec_receive_packet,
    avcodec_send_frame,
    avcodec_send_packet,
    avcodec_version,
}

#[no_mangle]
pub extern "C" fn ffvpx_functions() -> *const Entry {
    TABLE.as_ptr()
}
