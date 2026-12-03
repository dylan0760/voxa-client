//! Voxa in the background: while you are connected, a foreground service keeps Android
//! from freezing Voxa, and from taking its microphone away, when another app is on screen
//! or the screen is off. Only with Options ▸ Application ▸ "Keep Voxa running in the
//! background". Android shows the service's notification the whole time: tapping it opens
//! Voxa, and it has a Disconnect button.
//!
//! The service is a class of native methods only (tools/android_callbacks.rs); what it
//! does is here. Other apps cannot reach it, Android never starts it again by itself, and
//! it ends with the connection.
use jni::{
    errors::Result,
    objects::{GlobalRef, JObject, JString, JValue},
    JNIEnv,
};
use parking_lot::Mutex;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const SERVICE: &str = "io.github.dylan0760.voxa.BackgroundService";
/// What the notification's Disconnect button sends to the service.
const DISCONNECT: &str = "io.github.dylan0760.voxa.DISCONNECT";
const CHANNEL: &str = "voxa-background";
const NOTIFICATION: i32 = 82;
/// android.content.pm.ServiceInfo: what the service is in the foreground for.
const MEDIA_PLAYBACK: i32 = 2;
const MICROPHONE: i32 = 128;
/// PendingIntent.FLAG_IMMUTABLE | FLAG_UPDATE_CURRENT: nobody can change what a tap does.
const FIXED: i32 = 0x0400_0000 | 0x0800_0000;
/// Service.START_NOT_STICKY: not started again by Android once Voxa is gone.
const NOT_STICKY: i32 = 2;
/// A refusal by Android does not change sooner than this.
const RETRY: Duration = Duration::from_secs(3);
/// Android delivers a start within moments; after this one is taken as lost.
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// What the notification says.
#[derive(Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub text: String,
}

struct Running {
    service: GlobalRef,
    shown: Notice,
    /// The service says it uses the microphone (Android gives it to no other).
    microphone: bool,
    /// Keeps the phone's processor awake: the connection needs it with the screen off.
    awake: Option<GlobalRef>,
}

struct State {
    wanted: Option<Notice>,
    /// A start is on its way to the service (Android delivers it on the Java main thread).
    starting: Option<Instant>,
    /// When Android was last asked for something it may refuse.
    tried: Option<Instant>,
    running: Option<Running>,
}

static STATE: Mutex<State> = Mutex::new(State { wanted: None, starting: None, tried: None, running: None });
static DISCONNECT_ASKED: AtomicBool = AtomicBool::new(false);

/// Makes the service match what Voxa wants: `wanted` is what its notification says, None
/// for no service. `visible`: Voxa is on screen, the only time Android lets it start the
/// service or give it the microphone.
pub fn sync(wanted: Option<Notice>, visible: bool) {
    enum Work {
        Update { service: GlobalRef, notice: Notice, microphone: bool },
        Start,
        Stop(Running),
    }
    let check_mic = wanted.is_some() && visible && {
        let mut guard = STATE.lock();
        guard.running.as_ref().is_some_and(|r| !r.microphone) && due(&mut guard.tried)
    };
    let mic_granted = check_mic && crate::mobile::has_permission(crate::mobile::RECORD_AUDIO);
    let work = {
        let mut guard = STATE.lock();
        let State { wanted: want, starting, tried, running } = &mut *guard;
        *want = wanted;
        match (want.as_ref(), running.as_mut()) {
            (Some(notice), Some(run)) => {
                // The microphone was allowed after the service had started.
                let microphone = !run.microphone && mic_granted;
                if !microphone && run.shown == *notice {
                    None
                } else {
                    Some(Work::Update { service: run.service.clone(), notice: notice.clone(), microphone })
                }
            }
            (Some(_), None) => {
                if starting.is_some_and(|at| at.elapsed() < START_TIMEOUT) {
                    None
                } else {
                    *starting = None;
                    if visible && due(tried) {
                        *starting = Some(Instant::now());
                        Some(Work::Start)
                    } else {
                        None
                    }
                }
            }
            (None, Some(_)) => {
                *tried = None;
                running.take().map(Work::Stop)
            }
            // (A start still on its way finds nothing wanted, and the service ends itself.)
            (None, None) => None,
        }
    };
    match work {
        Some(Work::Update { service, notice, microphone }) => {
            let done = crate::mobile::with_env(|e, _| {
                if microphone {
                    foreground(e, service.as_obj(), &notice, true)
                } else {
                    notify(e, service.as_obj(), &notice)
                }
            });
            let mut guard = STATE.lock();
            if let Some(run) = guard.running.as_mut().filter(|r| r.service.as_raw() == service.as_raw()) {
                run.microphone |= microphone && done.is_some();
                if done.is_some() {
                    run.shown = notice;
                }
            }
        }
        Some(Work::Start) => {
            if !start() {
                STATE.lock().starting = None;
            }
        }
        Some(Work::Stop(run)) => stop(run),
        None => {}
    }
}

/// The notification's Disconnect button was tapped (told once).
pub fn take_disconnect() -> bool {
    DISCONNECT_ASKED.swap(false, Ordering::AcqRel)
}

/// Voxa ends: neither the service nor its notification stays behind.
pub fn shutdown() {
    let run = {
        let mut state = STATE.lock();
        state.wanted = None;
        state.starting = None;
        state.running.take()
    };
    if let Some(run) = run {
        stop(run);
    }
    // Also a start that is still on its way.
    crate::mobile::with_env(|e, activity| {
        let intent = service_intent(e, None)?;
        e.call_method(activity, "stopService", "(Landroid/content/Intent;)Z", &[JValue::Object(&intent)])?;
        Ok(())
    });
}

fn due(tried: &mut Option<Instant>) -> bool {
    if tried.is_some_and(|at| at.elapsed() < RETRY) {
        return false;
    }
    *tried = Some(Instant::now());
    true
}

/// Java said no to something: it goes to Android's log, and Voxa carries on.
fn clear(e: &mut JNIEnv) {
    if e.exception_check().unwrap_or(false) {
        let _ = e.exception_describe();
        let _ = e.exception_clear();
    }
}

fn system_service<'a>(e: &mut JNIEnv<'a>, context: &JObject, name: &str) -> Result<JObject<'a>> {
    let name = e.new_string(name)?;
    e.call_method(context, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&name)])?.l()
}

fn service_intent<'a>(e: &mut JNIEnv<'a>, action: Option<&str>) -> Result<JObject<'a>> {
    let intent = e.new_object("android/content/Intent", "()V", &[])?;
    let (package, class) = (e.new_string("io.github.dylan0760.voxa")?, e.new_string(SERVICE)?);
    e.call_method(
        &intent,
        "setClassName",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
        &[JValue::Object(&package), JValue::Object(&class)],
    )?;
    if let Some(action) = action {
        let action = e.new_string(action)?;
        e.call_method(&intent, "setAction", "(Ljava/lang/String;)Landroid/content/Intent;", &[JValue::Object(&action)])?;
    }
    Ok(intent)
}

/// Asks Android to start the service. Voxa is on screen, so this is an ordinary start:
/// if the service then cannot go to the foreground, it just ends.
fn start() -> bool {
    crate::mobile::with_env(|e, activity| {
        let intent = service_intent(e, None)?;
        e.call_method(activity, "startService", "(Landroid/content/Intent;)Landroid/content/ComponentName;", &[JValue::Object(&intent)])?;
        Ok(())
    })
    .is_some()
}

fn stop(run: Running) {
    crate::mobile::with_env(|e, _| {
        sleep_again(e, &run.awake);
        quit(e, run.service.as_obj());
        Ok(())
    });
    log::info!("Voxa no longer stays in the background");
}

/// Takes the notification away and ends the service.
fn quit(e: &mut JNIEnv, service: &JObject) {
    let _ = e.call_method(service, "stopForeground", "(Z)V", &[JValue::Bool(1)]);
    clear(e);
    let _ = e.call_method(service, "stopSelf", "()V", &[]);
    clear(e);
}

fn stay_awake(e: &mut JNIEnv, context: &JObject) -> Result<GlobalRef> {
    let power = system_service(e, context, "power")?;
    let tag = e.new_string("voxa:background")?;
    // PowerManager.PARTIAL_WAKE_LOCK: the processor only, not the screen.
    let lock = e
        .call_method(power, "newWakeLock", "(ILjava/lang/String;)Landroid/os/PowerManager$WakeLock;", &[JValue::Int(1), JValue::Object(&tag)])?
        .l()?;
    e.call_method(&lock, "setReferenceCounted", "(Z)V", &[JValue::Bool(0)])?;
    e.call_method(&lock, "acquire", "()V", &[])?;
    e.new_global_ref(lock)
}

fn sleep_again(e: &mut JNIEnv, awake: &Option<GlobalRef>) {
    if let Some(lock) = awake {
        let _ = e.call_method(lock.as_obj(), "release", "()V", &[]);
        clear(e);
    }
}

/// Voxa's sound bars. (The app icon is a filled square: Android draws a notification's
/// icon from its shape only, so that one is a white block in the status bar.)
pub(crate) fn small_icon(e: &mut JNIEnv, context: &JObject) -> Result<i32> {
    let resources = e.call_method(context, "getResources", "()Landroid/content/res/Resources;", &[])?.l()?;
    let package = e.call_method(context, "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
    let (name, kind) = (e.new_string("ic_stat_voxa")?, e.new_string("drawable")?);
    let id = e
        .call_method(
            resources,
            "getIdentifier",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
            &[JValue::Object(&name), JValue::Object(&kind), JValue::Object(&package)],
        )?
        .i()?;
    if id != 0 {
        return Ok(id);
    }
    let info = e.call_method(context, "getApplicationInfo", "()Landroid/content/pm/ApplicationInfo;", &[])?.l()?;
    e.get_field(info, "icon", "I")?.i()
}

/// The notification: quiet and there the whole time. A tap opens Voxa, and its button
/// leaves the server.
fn notification<'a>(e: &mut JNIEnv<'a>, context: &JObject, notice: &Notice) -> Result<JObject<'a>> {
    let manager = system_service(e, context, "notification")?;
    let id = e.new_string(CHANNEL)?;
    let name = e.new_string(crate::i18n::system_text("Voice"))?;
    // NotificationManager.IMPORTANCE_LOW: no sound, no pop-up.
    let channel = e.new_object(
        "android/app/NotificationChannel",
        "(Ljava/lang/String;Ljava/lang/CharSequence;I)V",
        &[JValue::Object(&id), JValue::Object(&name), JValue::Int(2)],
    )?;
    e.call_method(&channel, "setShowBadge", "(Z)V", &[JValue::Bool(0)])?;
    e.call_method(manager, "createNotificationChannel", "(Landroid/app/NotificationChannel;)V", &[JValue::Object(&channel)])?;
    let builder = e.new_object(
        "android/app/Notification$Builder",
        "(Landroid/content/Context;Ljava/lang/String;)V",
        &[JValue::Object(context), JValue::Object(&id)],
    )?;
    const BUILDER: &str = "Landroid/app/Notification$Builder;";
    let icon = small_icon(e, context)?;
    e.call_method(&builder, "setSmallIcon", format!("(I){BUILDER}"), &[JValue::Int(icon)])?;
    let (title, text) = (e.new_string(&notice.title)?, e.new_string(&notice.text)?);
    e.call_method(&builder, "setContentTitle", format!("(Ljava/lang/CharSequence;){BUILDER}"), &[JValue::Object(&title)])?;
    e.call_method(&builder, "setContentText", format!("(Ljava/lang/CharSequence;){BUILDER}"), &[JValue::Object(&text)])?;
    for (method, on) in [("setOngoing", 1), ("setShowWhen", 0), ("setOnlyAlertOnce", 1)] {
        e.call_method(&builder, method, format!("(Z){BUILDER}"), &[JValue::Bool(on)])?;
    }
    let category = e.new_string("service")?;
    e.call_method(&builder, "setCategory", format!("(Ljava/lang/String;){BUILDER}"), &[JValue::Object(&category)])?;
    const PENDING: &str = "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;";
    // A tap: Voxa, as from its icon (the one that is running comes to the front).
    let packages = e.call_method(context, "getPackageManager", "()Landroid/content/pm/PackageManager;", &[])?.l()?;
    let package = e.call_method(context, "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
    let launch =
        e.call_method(packages, "getLaunchIntentForPackage", "(Ljava/lang/String;)Landroid/content/Intent;", &[JValue::Object(&package)])?.l()?;
    if !launch.is_null() {
        let open = e
            .call_static_method(
                "android/app/PendingIntent",
                "getActivity",
                PENDING,
                &[JValue::Object(context), JValue::Int(0), JValue::Object(&launch), JValue::Int(FIXED)],
            )?
            .l()?;
        e.call_method(&builder, "setContentIntent", format!("(Landroid/app/PendingIntent;){BUILDER}"), &[JValue::Object(&open)])?;
    }
    // The button: only this service gets it, and it only takes the word "disconnect".
    let intent = service_intent(e, Some(DISCONNECT))?;
    let leave = e
        .call_static_method(
            "android/app/PendingIntent",
            "getService",
            PENDING,
            &[JValue::Object(context), JValue::Int(1), JValue::Object(&intent), JValue::Int(FIXED)],
        )?
        .l()?;
    let label = e.new_string(crate::i18n::system_text("Disconnect"))?;
    e.call_method(
        &builder,
        "addAction",
        format!("(ILjava/lang/CharSequence;Landroid/app/PendingIntent;){BUILDER}"),
        &[JValue::Int(0), JValue::Object(&label), JValue::Object(&leave)],
    )?;
    e.call_method(builder, "build", "()Landroid/app/Notification;", &[])?.l()
}

/// Puts the service in the foreground with its notification, saying what it is there for.
fn foreground(e: &mut JNIEnv, service: &JObject, notice: &Notice, microphone: bool) -> Result<()> {
    let notification = notification(e, service, notice)?;
    let sdk = e.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()?;
    if sdk >= 29 {
        // The microphone is a purpose of its own since Android 11.
        let purposes = MEDIA_PLAYBACK | if microphone && sdk >= 30 { MICROPHONE } else { 0 };
        e.call_method(
            service,
            "startForeground",
            "(ILandroid/app/Notification;I)V",
            &[JValue::Int(NOTIFICATION), JValue::Object(&notification), JValue::Int(purposes)],
        )?;
    } else {
        e.call_method(service, "startForeground", "(ILandroid/app/Notification;)V", &[JValue::Int(NOTIFICATION), JValue::Object(&notification)])?;
    }
    Ok(())
}

/// New words in the notification of the running service.
fn notify(e: &mut JNIEnv, service: &JObject, notice: &Notice) -> Result<()> {
    let notification = notification(e, service, notice)?;
    let manager = system_service(e, service, "notification")?;
    e.call_method(manager, "notify", "(ILandroid/app/Notification;)V", &[JValue::Int(NOTIFICATION), JValue::Object(&notification)])?;
    Ok(())
}

fn action(e: &mut JNIEnv, intent: &JObject) -> Option<String> {
    if intent.is_null() {
        return None;
    }
    let action = e.call_method(intent, "getAction", "()Ljava/lang/String;", &[]).ok()?.l().ok()?;
    if action.is_null() {
        return None;
    }
    let action = JString::from(action);
    let text: Option<String> = e.get_string(&action).ok().map(Into::into);
    text
}

fn microphone_allowed(e: &mut JNIEnv, context: &JObject) -> bool {
    (|| -> Result<bool> {
        let permission = e.new_string(crate::mobile::RECORD_AUDIO)?;
        Ok(e.call_method(context, "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(&permission)])?.i()? == 0)
    })()
    .unwrap_or(false)
}

#[no_mangle]
pub extern "system" fn Java_io_github_dylan0760_voxa_BackgroundService_onBind(_: JNIEnv, _: JObject, _: JObject) -> jni::sys::jobject {
    std::ptr::null_mut()
}

#[no_mangle]
pub extern "system" fn Java_io_github_dylan0760_voxa_BackgroundService_onStartCommand(
    mut e: JNIEnv,
    service: JObject,
    intent: JObject,
    _flags: i32,
    _start: i32,
) -> i32 {
    let action = action(&mut e, &intent);
    clear(&mut e);
    let mut guard = STATE.lock();
    let State { wanted, starting, running, .. } = &mut *guard;
    if action.as_deref() == Some(DISCONNECT) {
        // Voxa leaves the server itself (`take_disconnect`), and with the connection the
        // service goes. Without a running Voxa there is nothing to leave.
        if running.is_some() {
            DISCONNECT_ASKED.store(true, Ordering::Release);
        } else {
            quit(&mut e, &service);
        }
        return NOT_STICKY;
    }
    *starting = None;
    let Some(notice) = wanted.clone() else {
        // The connection ended before Android got round to starting the service.
        if let Some(run) = running.take() {
            sleep_again(&mut e, &run.awake);
        }
        quit(&mut e, &service);
        return NOT_STICKY;
    };
    // With the microphone if Voxa may use it, and without if Android refuses it here.
    let microphone = microphone_allowed(&mut e, &service);
    clear(&mut e);
    let mut started = None;
    if microphone && foreground(&mut e, &service, &notice, true).is_ok() {
        started = Some(true);
    } else {
        clear(&mut e);
        if foreground(&mut e, &service, &notice, false).is_ok() {
            started = Some(false);
        }
    }
    clear(&mut e);
    match (started, e.new_global_ref(&service)) {
        (Some(microphone), Ok(global)) => {
            let awake = match running.take() {
                Some(run) => run.awake,
                None => stay_awake(&mut e, &service).ok(),
            };
            clear(&mut e);
            log::info!("Voxa stays in the background while connected ({} the microphone)", if microphone { "with" } else { "without" });
            *running = Some(Running { service: global, shown: notice, microphone, awake });
        }
        _ => {
            clear(&mut e);
            log::warn!("Android did not let Voxa stay in the background");
            if let Some(run) = running.take() {
                sleep_again(&mut e, &run.awake);
            }
            quit(&mut e, &service);
        }
    }
    NOT_STICKY
}

#[no_mangle]
pub extern "system" fn Java_io_github_dylan0760_voxa_BackgroundService_onDestroy(mut e: JNIEnv, service: JObject) {
    let mut state = STATE.lock();
    if state.running.as_ref().is_some_and(|run| e.is_same_object(run.service.as_obj(), &service).unwrap_or(false)) {
        if let Some(run) = state.running.take() {
            sleep_again(&mut e, &run.awake);
        }
    }
}
