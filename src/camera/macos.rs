//! Camera capture with AVFoundation.
//!
//! The capture output delivers `CVPixelBuffer`s in the bi-planar full-range 4:2:0 format that GPUI's Metal
//! renderer samples directly, so a frame reaches the screen with no CPU copy and no texture upload. The session
//! mirrors the picture, like a selfie view, so no per-frame work is needed for that either.

use std::future::Future;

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
use objc2_core_video::{
    CVPixelBuffer, kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString};

use super::FrameSlot;

/// One camera frame, ready for GPUI's `surface()` element.
#[derive(Clone)]
pub struct VideoFrame(CFRetained<CVPixelBuffer>);

// SAFETY: a `CVPixelBuffer` is a reference-counted CoreFoundation object. Retain and release are thread-safe, and
// nothing here writes to the buffer after capture hands it over, so moving the handle between threads is sound.
unsafe impl Send for VideoFrame {}

impl VideoFrame {
    pub fn pixel_buffer(&self) -> CFRetained<CVPixelBuffer> {
        self.0.clone()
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
        let device = unsafe { AVCaptureDevice::defaultDeviceWithMediaType(media_type) }
            .ok_or_else(|| anyhow!("No camera found"))?;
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

            // GPUI's Metal renderer only samples this format, and it is the camera's native one, so asking for it
            // costs no conversion.
            let key: &NSString = cf_string_as_ns(kCVPixelBufferPixelFormatTypeKey);
            let format = NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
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

            if let Some(connection) = output.connectionWithMediaType(media_type)
                && connection.isVideoMirroringSupported()
            {
                connection.setAutomaticallyAdjustsVideoMirroring(false);
                connection.setVideoMirrored(true);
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
            // Runs on the frame queue, once per captured frame: keep it to a swap and a wake-up.
            let Some(image) = (unsafe { sample_buffer.image_buffer() }) else {
                return;
            };
            let ivars = self.ivars();
            *ivars.slot.lock().expect("the frame slot is never poisoned") = Some(VideoFrame(image));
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
