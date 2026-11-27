//! Camera capture with AVFoundation, shared by macOS and iOS.
//!
//! The session mirrors the picture like a selfie view, and on iOS turns it upright, so no per-frame work is needed
//! for either. How a frame reaches the screen differs per platform, because each takes its most direct path:
//!
//! - macOS: the output delivers bi-planar full-range 4:2:0 `CVPixelBuffer`s, which GPUI's Metal renderer samples
//!   directly through `surface()`. No CPU copy and no texture upload.
//! - iOS: the mobile renderer cannot draw `surface()`, and the platform's own preview view would sit under GPUI's
//!   opaque layer. So the output delivers BGRA, and the capture queue copies each frame into a `RenderImage` that
//!   `img()` draws. That costs one copy and one texture upload per frame, all off the UI thread except the upload.

use std::future::Future;
#[cfg(target_os = "ios")]
use std::sync::Arc;

use anyhow::{Context as _, anyhow};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput,
    AVCaptureOutput, AVCaptureSession, AVCaptureSessionPreset1280x720, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeVideo,
};
use objc2_core_foundation::{CFRetained, CFString};
use objc2_core_media::CMSampleBuffer;
#[cfg(target_os = "macos")]
use objc2_core_video::kCVPixelFormatType_420YpCbCr8BiPlanarFullRange;
use objc2_core_video::{CVPixelBuffer, kCVPixelBufferPixelFormatTypeKey};
use objc2_foundation::{NSDictionary, NSNumber, NSString};

use super::FrameSlot;

/// One camera frame, ready for GPUI's `surface()` element.
#[cfg(target_os = "macos")]
#[derive(Clone)]
pub struct VideoFrame(CFRetained<CVPixelBuffer>);

// SAFETY: a `CVPixelBuffer` is a reference-counted CoreFoundation object. Retain and release are thread-safe, and
// nothing here writes to the buffer after capture hands it over, so moving the handle between threads is sound.
#[cfg(target_os = "macos")]
unsafe impl Send for VideoFrame {}

#[cfg(target_os = "macos")]
impl VideoFrame {
    fn capture(buffer: CFRetained<CVPixelBuffer>) -> Option<Self> {
        Some(Self(buffer))
    }

    pub fn pixel_buffer(&self) -> CFRetained<CVPixelBuffer> {
        self.0.clone()
    }

    /// Nothing to release: the renderer samples the buffer, and dropping the handle returns it to the pool.
    pub fn release(self, _cx: &mut gpui_kit::App) {}
}

/// One camera frame as a decoded image, ready for GPUI's `img()` element.
#[cfg(target_os = "ios")]
#[derive(Clone)]
pub struct VideoFrame(Arc<gpui_kit::RenderImage>);

#[cfg(target_os = "ios")]
impl VideoFrame {
    /// Copies the BGRA buffer row by row (rows may be padded) into a `RenderImage`, which stores BGRA too.
    fn capture(buffer: CFRetained<CVPixelBuffer>) -> Option<Self> {
        use objc2_core_video::{
            CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
            CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
            CVPixelBufferUnlockBaseAddress,
        };

        let width = CVPixelBufferGetWidth(&buffer);
        let height = CVPixelBufferGetHeight(&buffer);
        let stride = CVPixelBufferGetBytesPerRow(&buffer);
        let row = width * 4;
        let mut bytes = Vec::with_capacity(row * height);
        unsafe {
            if CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags::ReadOnly) != 0 {
                return None;
            }
            let base = CVPixelBufferGetBaseAddress(&buffer).cast::<u8>();
            if !base.is_null() {
                for y in 0..height {
                    bytes.extend_from_slice(std::slice::from_raw_parts(base.add(y * stride), row));
                }
            }
            CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags::ReadOnly);
        }
        let image = image::RgbaImage::from_raw(width as u32, height as u32, bytes)?;
        let frame = image::Frame::new(image);
        Some(Self(Arc::new(gpui_kit::RenderImage::new(vec![frame]))))
    }

    pub fn image(&self) -> Arc<gpui_kit::RenderImage> {
        self.0.clone()
    }

    /// Frees the frame's texture in the sprite atlas. Every replaced frame must come through here, or each one
    /// stays in GPU memory.
    pub fn release(self, cx: &mut gpui_kit::App) {
        cx.drop_image(self.0, None);
    }
}

/// Resolves to whether the app may use the camera, asking the person when they have not decided yet.
pub fn request_access() -> impl Future<Output = bool> {
    let (answer, answered) = async_channel::bounded(1);
    match unsafe { AVMediaTypeVideo } {
        Some(media_type) => {
            match unsafe { AVCaptureDevice::authorizationStatusForMediaType(media_type) } {
                AVAuthorizationStatus::Authorized => {
                    let _ = answer.try_send(true);
                }
                AVAuthorizationStatus::NotDetermined => {
                    // AVFoundation calls the handler on an arbitrary queue.
                    let handler = RcBlock::new(move |granted: Bool| {
                        let _ = answer.try_send(granted.as_bool());
                    });
                    unsafe {
                        AVCaptureDevice::requestAccessForMediaType_completionHandler(
                            media_type, &handler,
                        )
                    };
                }
                _ => {
                    let _ = answer.try_send(false);
                }
            }
        }
        None => {
            let _ = answer.try_send(false);
        }
    }
    async move { answered.recv().await.unwrap_or(false) }
}

/// A running capture session. Dropping it stops the camera.
pub struct Capture {
    session: SessionHandle,
    /// `startRunning` and `stopRunning` block until the hardware responds, so they run on this serial queue instead
    /// of the UI thread.
    session_queue: DispatchRetained<DispatchQueue>,
    _output: Retained<AVCaptureVideoDataOutput>,
    _delegate: Retained<FrameDelegate>,
    _frame_queue: DispatchRetained<DispatchQueue>,
}

impl Capture {
    pub fn start(slot: FrameSlot, wake: async_channel::Sender<()>) -> anyhow::Result<Self> {
        let media_type = unsafe { AVMediaTypeVideo }
            .ok_or_else(|| anyhow!("AVFoundation has no video media type"))?;
        let device = default_camera(media_type).ok_or_else(|| anyhow!("No camera found"))?;
        let input = unsafe { AVCaptureDeviceInput::deviceInputWithDevice_error(&device) }
            .map_err(|error| anyhow!("{}", error.localizedDescription()))
            .context("The camera could not be opened")?;

        let session = unsafe { AVCaptureSession::new() };
        let output = unsafe { AVCaptureVideoDataOutput::new() };
        let delegate = FrameDelegate::new(slot, wake);
        let frame_queue = DispatchQueue::new("eu.openmeets.gpui.camera.frames", None);

        unsafe {
            session.beginConfiguration();
            if session.canSetSessionPreset(AVCaptureSessionPreset1280x720) {
                session.setSessionPreset(AVCaptureSessionPreset1280x720);
            }
            if !session.canAddInput(&input) {
                session.commitConfiguration();
                return Err(anyhow!("The camera input cannot join the capture session"));
            }
            session.addInput(&input);

            let key: &NSString = cf_string_as_ns(kCVPixelBufferPixelFormatTypeKey);
            let format = NSNumber::new_u32(PIXEL_FORMAT);
            let settings =
                NSDictionary::<NSString, AnyObject>::from_slices(&[key], &[format.as_ref()]);
            output.setVideoSettings(Some(&settings));
            // A late frame is worth nothing in a call; drop it rather than build latency.
            output.setAlwaysDiscardsLateVideoFrames(true);
            output.setSampleBufferDelegate_queue(
                Some(ProtocolObject::from_ref(&*delegate)),
                Some(&frame_queue),
            );
            if !session.canAddOutput(&output) {
                session.commitConfiguration();
                return Err(anyhow!("The camera output cannot join the capture session"));
            }
            session.addOutput(&output);

            if let Some(connection) = output.connectionWithMediaType(media_type) {
                if connection.isVideoMirroringSupported() {
                    connection.setAutomaticallyAdjustsVideoMirroring(false);
                    connection.setVideoMirrored(true);
                }
                // The sensor delivers landscape frames; the phone UI is portrait.
                #[cfg(target_os = "ios")]
                if connection.isVideoRotationAngleSupported(90.0) {
                    connection.setVideoRotationAngle(90.0);
                }
            }
            session.commitConfiguration();
        }

        let session = SessionHandle(session);
        let session_queue = DispatchQueue::new("eu.openmeets.gpui.camera.session", None);
        let running = session.clone();
        session_queue.exec_async(move || running.start_running());

        Ok(Self {
            session,
            session_queue,
            _output: output,
            _delegate: delegate,
            _frame_queue: frame_queue,
        })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let session = self.session.clone();
        self.session_queue
            .exec_async(move || session.stop_running());
    }
}

/// GPUI's macOS Metal renderer only samples this format through `surface()`, and it is the camera's native one, so
/// asking for it costs no conversion.
#[cfg(target_os = "macos")]
const PIXEL_FORMAT: u32 = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange;
/// `RenderImage` stores BGRA, so asking the camera for it makes the per-frame copy a plain row copy.
#[cfg(target_os = "ios")]
const PIXEL_FORMAT: u32 = objc2_core_video::kCVPixelFormatType_32BGRA;

#[cfg(target_os = "macos")]
fn default_camera(
    media_type: &objc2_av_foundation::AVMediaType,
) -> Option<Retained<AVCaptureDevice>> {
    unsafe { AVCaptureDevice::defaultDeviceWithMediaType(media_type) }
}

/// The front camera: a call shows the person holding the phone.
#[cfg(target_os = "ios")]
fn default_camera(
    media_type: &objc2_av_foundation::AVMediaType,
) -> Option<Retained<AVCaptureDevice>> {
    use objc2_av_foundation::{AVCaptureDevicePosition, AVCaptureDeviceTypeBuiltInWideAngleCamera};
    unsafe {
        AVCaptureDevice::defaultDeviceWithDeviceType_mediaType_position(
            AVCaptureDeviceTypeBuiltInWideAngleCamera,
            Some(media_type),
            AVCaptureDevicePosition::Front,
        )
        .or_else(|| AVCaptureDevice::defaultDeviceWithMediaType(media_type))
    }
}

#[derive(Clone)]
struct SessionHandle(Retained<AVCaptureSession>);

// SAFETY: Apple documents `startRunning` and `stopRunning` as safe to call from a background serial queue, and
// that is the only place this handle is used after configuration on the main thread finishes.
unsafe impl Send for SessionHandle {}

impl SessionHandle {
    // Methods, not field access, so closures capture the `Send` handle rather than the session inside it.
    fn start_running(&self) {
        unsafe { self.0.startRunning() }
    }

    fn stop_running(&self) {
        unsafe { self.0.stopRunning() }
    }
}

/// Bridges a CoreFoundation string constant to the `NSString` it is toll-free bridged with.
fn cf_string_as_ns(string: &CFString) -> &NSString {
    // SAFETY: `CFString` and `NSString` are toll-free bridged; they are the same object.
    unsafe { &*(string as *const CFString).cast::<NSString>() }
}

struct DelegateIvars {
    slot: FrameSlot,
    wake: async_channel::Sender<()>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the delegate implements no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "OpenMeetGpuiCameraDelegate"]
    #[ivars = DelegateIvars]
    struct FrameDelegate;

    unsafe impl NSObjectProtocol for FrameDelegate {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for FrameDelegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn capture_output(
            &self,
            _output: &AVCaptureOutput,
            sample_buffer: &CMSampleBuffer,
            _connection: &AVCaptureConnection,
        ) {
            // Runs on the frame queue, once per captured frame: keep it to a conversion, a swap, and a wake-up.
            let Some(frame) =
                (unsafe { sample_buffer.image_buffer() }).and_then(VideoFrame::capture)
            else {
                return;
            };
            let ivars = self.ivars();
            let replaced = ivars
                .slot
                .lock()
                .expect("the frame slot is never poisoned")
                .replace(frame);
            // A frame the UI never took was never uploaded, so dropping it is enough.
            drop(replaced);
            // A full channel already holds a wake-up for this frame's slot.
            let _ = ivars.wake.try_send(());
        }
    }
);

impl FrameDelegate {
    fn new(slot: FrameSlot, wake: async_channel::Sender<()>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(DelegateIvars { slot, wake });
        unsafe { msg_send![super(this), init] }
    }
}
