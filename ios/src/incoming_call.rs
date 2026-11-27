//! Incoming calls through CallKit, the system call screen.
//!
//! Reporting an incoming call makes iOS show its full-screen call UI, ring, and wake a locked phone, the same as for
//! a phone call. That only works while the app runs, so `ring` holds a background task from the moment it is asked
//! until the call is answered or ended, which keeps the app alive after the phone locks.
//!
//! In production a server wakes a suspended app with a VoIP push (PushKit), and the app reports the call from that
//! push. PushKit needs the Push Notifications capability, which a free Apple team cannot use, so this proof of
//! concept rings from a timer instead. The CallKit half is the same.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use gpui_kit::SharedString;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, MainThreadMarker, define_class, msg_send};
use objc2_call_kit::{
    CXAnswerCallAction, CXCallUpdate, CXEndCallAction, CXHandle, CXHandleType, CXProvider,
    CXProviderConfiguration, CXProviderDelegate,
};
use objc2_foundation::{NSError, NSNumber, NSSet, NSString, NSUUID};
use objc2_ui_kit::{UIApplication, UIBackgroundTaskInvalid};

use crate::meeting::ring::{CallOutcome, IncomingCalls};

pub struct CallKit {
    provider: Retained<CXProvider>,
    // The provider holds its delegate weakly.
    delegate: Retained<ProviderDelegate>,
}

impl CallKit {
    /// Creates the app's CallKit provider. Call on the main thread; its delegate also runs there.
    pub fn new() -> Self {
        let configuration = unsafe { CXProviderConfiguration::new() };
        unsafe {
            configuration.setSupportsVideo(true);
            configuration.setMaximumCallGroups(1);
            configuration.setMaximumCallsPerCallGroup(1);
            // Simulated calls stay out of the Phone app's Recents.
            configuration.setIncludesCallsInRecents(false);
            let generic = NSNumber::new_isize(CXHandleType::Generic.0);
            configuration.setSupportedHandleTypes(&NSSet::from_slice(&[&*generic]));
        }
        let provider =
            unsafe { CXProvider::initWithConfiguration(CXProvider::alloc(), &configuration) };
        let delegate = ProviderDelegate::new();
        // No queue: CallKit calls the delegate on the main queue.
        unsafe { provider.setDelegate_queue(Some(ProtocolObject::from_ref(&*delegate)), None) };
        Self { provider, delegate }
    }
}

impl IncomingCalls for CallKit {
    fn ring(&self, caller: SharedString, delay: Duration) -> async_channel::Receiver<CallOutcome> {
        let (outcome, outcomes) = async_channel::bounded(1);
        let mtm = MainThreadMarker::new().expect("calls ring from the UI thread");
        let background = BackgroundTask::begin(mtm);

        let provider = MainThreadBound::new(self.provider.clone(), mtm);
        let delegate = MainThreadBound::new(self.delegate.clone(), mtm);
        let when = DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW);
        let scheduled = DispatchQueue::main().after(when, move || {
            let mtm = MainThreadMarker::new().expect("the main queue runs on the main thread");
            report_incoming_call(
                provider.get(mtm),
                delegate.get(mtm),
                &caller,
                Pending {
                    outcome,
                    _background: background,
                },
            );
        });
        if scheduled.is_err() {
            log::error!("could not schedule the incoming call");
        }
        outcomes
    }
}

fn report_incoming_call(
    provider: &CXProvider,
    delegate: &ProviderDelegate,
    caller: &str,
    pending: Pending,
) {
    let uuid = NSUUID::new();
    let name = NSString::from_str(caller);
    let update = unsafe { CXCallUpdate::new() };
    unsafe {
        let handle = CXHandle::initWithType_value(CXHandle::alloc(), CXHandleType::Generic, &name);
        update.setRemoteHandle(Some(&handle));
        update.setLocalizedCallerName(Some(&name));
        update.setHasVideo(true);
    }

    let key = uuid.UUIDString().to_string();
    let calls = delegate.ivars().calls.clone();
    calls.insert(key.clone(), pending);

    // The completion runs on the delegate queue, which is the main queue.
    let completion = RcBlock::new(move |error: *mut NSError| {
        if let Some(error) = unsafe { error.as_ref() } {
            log::error!(
                "iOS refused the incoming call: {}",
                error.localizedDescription()
            );
            if let Some(pending) = calls.take(&key) {
                pending.finish(CallOutcome::Failed);
            }
        }
    });
    unsafe {
        provider.reportNewIncomingCallWithUUID_update_completion(&uuid, &update, &completion)
    };
}

/// A call that is ringing or scheduled, and what to do when it resolves.
struct Pending {
    outcome: async_channel::Sender<CallOutcome>,
    /// Held only so the app keeps running until the call resolves; dropping it ends the background task.
    _background: BackgroundTask,
}

impl Pending {
    fn finish(self, outcome: CallOutcome) {
        let _ = self.outcome.try_send(outcome);
        // Dropping the background task ends it.
    }
}

/// Keeps the app running in the background until dropped, or until iOS's background time runs out (about 30
/// seconds), whichever comes first. A task must end before that time runs out, or iOS terminates the app, so the
/// expiration handler ends it too.
struct BackgroundTask(Arc<AtomicUsize>);

impl BackgroundTask {
    fn begin(mtm: MainThreadMarker) -> Self {
        let invalid = unsafe { UIBackgroundTaskInvalid };
        let task = Arc::new(AtomicUsize::new(invalid));
        let expired = task.clone();
        let on_expiration = RcBlock::new(move || end_background_task(&expired));
        let name = NSString::from_str("eu.openmeets.gpui.incoming-call");
        let id = UIApplication::sharedApplication(mtm)
            .beginBackgroundTaskWithName_expirationHandler(Some(&name), Some(&on_expiration));
        task.store(id, Ordering::SeqCst);
        Self(task)
    }
}

impl Drop for BackgroundTask {
    fn drop(&mut self) {
        end_background_task(&self.0);
    }
}

/// Ends the task once, whichever of expiration and drop comes first. UIKit is main-thread only, and every path here
/// runs on the main queue.
fn end_background_task(task: &AtomicUsize) {
    let invalid = unsafe { UIBackgroundTaskInvalid };
    let id = task.swap(invalid, Ordering::SeqCst);
    if id != invalid
        && let Some(mtm) = MainThreadMarker::new()
    {
        UIApplication::sharedApplication(mtm).endBackgroundTask(id);
    }
}

/// Calls by UUID string. Completion blocks hold a clone, because they outlive a borrow of the delegate.
#[derive(Clone, Default)]
struct Calls(Arc<Mutex<HashMap<String, Pending>>>);

impl Calls {
    fn insert(&self, key: String, pending: Pending) {
        self.0.lock().expect("never poisoned").insert(key, pending);
    }

    fn take(&self, key: &str) -> Option<Pending> {
        self.0.lock().expect("never poisoned").remove(key)
    }

    fn drain(&self) -> Vec<Pending> {
        self.0
            .lock()
            .expect("never poisoned")
            .drain()
            .map(|(_, pending)| pending)
            .collect()
    }
}

struct DelegateIvars {
    calls: Calls,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the delegate implements no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "OpenMeetGpuiCallKitDelegate"]
    #[ivars = DelegateIvars]
    struct ProviderDelegate;

    unsafe impl NSObjectProtocol for ProviderDelegate {}

    unsafe impl CXProviderDelegate for ProviderDelegate {
        #[unsafe(method(providerDidReset:))]
        fn provider_did_reset(&self, _provider: &CXProvider) {
            for pending in self.ivars().calls.drain() {
                pending.finish(CallOutcome::Failed);
            }
        }

        #[unsafe(method(provider:performAnswerCallAction:))]
        fn provider_perform_answer(&self, _provider: &CXProvider, action: &CXAnswerCallAction) {
            let key = unsafe { action.callUUID() }.UUIDString().to_string();
            unsafe { action.fulfill() };
            if let Some(pending) = self.ivars().calls.take(&key) {
                pending.finish(CallOutcome::Answered);
            }
        }

        #[unsafe(method(provider:performEndCallAction:))]
        fn provider_perform_end(&self, _provider: &CXProvider, action: &CXEndCallAction) {
            let key = unsafe { action.callUUID() }.UUIDString().to_string();
            unsafe { action.fulfill() };
            if let Some(pending) = self.ivars().calls.take(&key) {
                pending.finish(CallOutcome::Declined);
            }
        }
    }
);

impl ProviderDelegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(DelegateIvars {
            calls: Calls::default(),
        });
        unsafe { msg_send![super(this), init] }
    }
}
