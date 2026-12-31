/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! `/dev/audio` for cubeb, the library that Firefox plays sound with.

pub mod sound;

use cubeb_backend::{
    capi, capi_new, ffi, ContextOps, DeviceId, DeviceInfo, DeviceRef, DeviceType, Error, InputProcessingParams, Ops,
    Result, SampleFormat, Stream, StreamOps, StreamParams, StreamParamsRef, StreamPrefs,
};
use sound::{End, Frame, Mixer, Source, Voice, BLOCK};
use std::ffi::{c_char, c_int, c_long, c_void, CStr};
use std::ptr::null;

static OPS: Ops = capi_new!(Context, Playback);

/// # Safety
///
/// For cubeb_init, which gives valid pointers.
#[no_mangle]
pub unsafe extern "C" fn plan9_rust_init(context: *mut *mut ffi::cubeb, name: *const c_char) -> c_int {
    capi::capi_init::<Context>(context, name)
}

/// cubeb reads the first field.
#[repr(C)]
struct Context {
    ops: *const Ops,
    mixer: Mixer,
}

const NAME: &CStr = c"/dev/audio";

impl ContextOps for Context {
    fn init(_: Option<&CStr>) -> Result<Box<Self>> {
        if !sound::exists() {
            return Err(Error::DeviceUnavailable);
        }
        let mixer = Mixer::new(sound::rate()).map_err(|_| Error::Error)?;
        Ok(Box::new(Self { ops: &OPS, mixer }))
    }

    fn backend_id(&mut self) -> &CStr {
        c"plan9-rust"
    }

    fn max_channel_count(&mut self) -> Result<u32> {
        Ok(2)
    }

    fn min_latency(&mut self, _: StreamParams) -> Result<u32> {
        Ok(2 * BLOCK as u32)
    }

    fn preferred_sample_rate(&mut self) -> Result<u32> {
        Ok(self.mixer.rate())
    }

    fn supported_input_processing_params(&mut self) -> Result<InputProcessingParams> {
        Ok(InputProcessingParams::NONE)
    }

    /// The one device. Its names are constants, so there is nothing to free but the list.
    fn enumerate_devices(&mut self, devtype: DeviceType) -> Result<Box<[DeviceInfo]>> {
        if !devtype.contains(DeviceType::OUTPUT) {
            return Ok(Box::new([]));
        }
        let (rate, formats) = (self.mixer.rate(), ffi::CUBEB_DEVICE_FMT_S16NE | ffi::CUBEB_DEVICE_FMT_F32NE);
        let device = ffi::cubeb_device_info {
            devid: NAME.as_ptr().cast(),
            device_id: NAME.as_ptr(),
            friendly_name: NAME.as_ptr(),
            group_id: NAME.as_ptr(),
            vendor_name: null(),
            device_type: ffi::CUBEB_DEVICE_TYPE_OUTPUT,
            state: ffi::CUBEB_DEVICE_STATE_ENABLED,
            preferred: ffi::CUBEB_DEVICE_PREF_ALL,
            format: formats,
            default_format: ffi::CUBEB_DEVICE_FMT_F32NE,
            max_channels: 2,
            default_rate: rate,
            max_rate: rate,
            min_rate: rate,
            latency_lo: 2 * BLOCK as u32,
            latency_hi: rate,
        };
        Ok(Box::new([device.into()]))
    }

    fn device_collection_destroy(&mut self, _: Box<[DeviceInfo]>) -> Result<()> {
        Ok(())
    }

    fn stream_init(
        &mut self,
        _: Option<&CStr>,
        _: DeviceId,
        input: Option<&StreamParamsRef>,
        _: DeviceId,
        output: Option<&StreamParamsRef>,
        latency: u32,
        data_callback: ffi::cubeb_data_callback,
        state_callback: ffi::cubeb_state_callback,
        user: *mut c_void,
    ) -> Result<Stream> {
        let (None, Some(output)) = (input, output) else { return Err(Error::NotSupported) };
        if output.prefs().contains(StreamPrefs::LOOPBACK) {
            return Err(Error::NotSupported);
        }
        let format = output.format();
        let channels = output.channels() as usize;
        if !(1..=2).contains(&channels) || ![SampleFormat::S16LE, SampleFormat::Float32LE].contains(&format) {
            return Err(Error::InvalidFormat);
        }
        let (Some(data), Some(state)) = (data_callback, state_callback) else { return Err(Error::InvalidParameter) };

        let mut playback = Box::new(Playback { context: self, user, state, voice: None });
        let source = Callbacks { stream: &raw mut *playback as *mut _, user, data, state, format, channels, buffer: Vec::new() };
        let voice = Voice::new(&self.mixer, output.rate(), latency, source).map_err(|_| Error::Error)?;
        playback.voice = Some(voice);
        // SAFETY: this is what the functions of the stream in OPS expect.
        Ok(unsafe { Stream::from_ptr(Box::into_raw(playback) as *mut _) })
    }

    fn register_device_collection_changed(
        &mut self,
        _: DeviceType,
        _: ffi::cubeb_device_collection_changed_callback,
        _: *mut c_void,
    ) -> Result<()> {
        // It never does.
        Ok(())
    }
}

type State = unsafe extern "C" fn(*mut ffi::cubeb_stream, *mut c_void, ffi::cubeb_state);
type Data = unsafe extern "C" fn(*mut ffi::cubeb_stream, *mut c_void, *const c_void, *mut c_void, c_long) -> c_long;

/// What cubeb asks for samples and tells about the end, on the thread of the voice
struct Callbacks {
    stream: *mut ffi::cubeb_stream,
    user: *mut c_void,
    data: Data,
    state: State,
    format: SampleFormat,
    channels: usize,
    /// Large enough for both formats, and aligned for them
    buffer: Vec<f32>,
}

// SAFETY: cubeb's callbacks are made to be called from any thread.
unsafe impl Send for Callbacks {}

impl Source for Callbacks {
    fn fill(&mut self, block: &mut [Frame]) -> Option<usize> {
        self.buffer.clear();
        self.buffer.resize(block.len() * self.channels, 0.0);
        let to = self.buffer.as_mut_ptr();
        // SAFETY: the buffer has room for as many frames of either format.
        let n = unsafe { (self.data)(self.stream, self.user, null(), to.cast(), block.len() as c_long) };
        let n = usize::try_from(n).ok()?.min(block.len());
        let channels = self.channels;
        let put = |sample: &dyn Fn(usize) -> f32, block: &mut [Frame]| {
            for (i, frame) in block[..n].iter_mut().enumerate() {
                *frame = [sample(i * channels), sample(i * channels + channels - 1)];
            }
        };
        if self.format == SampleFormat::S16LE {
            // SAFETY: a vector of f32 has the alignment and more than the length.
            let whole = unsafe { std::slice::from_raw_parts(to as *const i16, n * channels) };
            put(&|i| f32::from(whole[i]) / 32768.0, block);
        } else {
            put(&|i| self.buffer[i], block);
        }
        Some(n)
    }

    fn ended(&mut self, how: End) {
        let state = if how == End::Drained { ffi::CUBEB_STATE_DRAINED } else { ffi::CUBEB_STATE_ERROR };
        // SAFETY: the stream is there until its voice is gone.
        unsafe { (self.state)(self.stream, self.user, state) }
    }
}

/// cubeb reads the first two fields.
#[repr(C)]
struct Playback {
    context: *const Context,
    user: *mut c_void,
    state: State,
    voice: Option<Voice>,
}

impl Playback {
    fn voice(&self) -> Result<&Voice> {
        self.voice.as_ref().ok_or(Error::Error)
    }

    fn tell(&mut self, state: ffi::cubeb_state) {
        // SAFETY: this is the stream, and lives as long.
        unsafe { (self.state)(self as *mut _ as *mut _, self.user, state) }
    }
}

impl StreamOps for Playback {
    fn start(&mut self) -> Result<()> {
        self.voice()?.start();
        self.tell(ffi::CUBEB_STATE_STARTED);
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        self.voice()?.stop();
        self.tell(ffi::CUBEB_STATE_STOPPED);
        Ok(())
    }

    fn position(&mut self) -> Result<u64> {
        Ok(self.voice()?.position())
    }

    fn latency(&mut self) -> Result<u32> {
        Ok(self.voice()?.latency())
    }

    fn input_latency(&mut self) -> Result<u32> {
        Err(Error::NotSupported)
    }

    fn set_volume(&mut self, volume: f32) -> Result<()> {
        self.voice()?.set_gain(volume);
        Ok(())
    }

    fn set_name(&mut self, _: &CStr) -> Result<()> {
        Ok(())
    }

    fn current_device(&mut self) -> Result<&DeviceRef> {
        Err(Error::NotSupported)
    }

    fn set_input_mute(&mut self, _: bool) -> Result<()> {
        Err(Error::NotSupported)
    }

    fn set_input_processing_params(&mut self, _: InputProcessingParams) -> Result<()> {
        Err(Error::NotSupported)
    }

    fn device_destroy(&mut self, _: &DeviceRef) -> Result<()> {
        Err(Error::NotSupported)
    }

    fn register_device_changed_callback(&mut self, _: ffi::cubeb_device_changed_callback) -> Result<()> {
        // There is only one.
        Ok(())
    }
}
