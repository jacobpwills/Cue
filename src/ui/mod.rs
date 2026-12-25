pub mod popover;
pub mod status_bar;
pub mod views;

use crate::audio::{detect_spotify_device, PlaybackDevice};
use crate::config::{
    is_launch_at_login_enabled, set_launch_at_login, AppConfig, BarFormat, BarWidth,
};
use crate::spotify::{
    fetch_artwork_bytes, open_spotify, query_artwork_url_and_position, query_spotify,
    spotify_command, spotify_seek, PlayerState, TrackInfo,
};
use crate::ui::popover::{PopoverContent, POPOVER_HEIGHT, POPOVER_WIDTH};
use crate::ui::status_bar::StatusBarAssets;
use crate::ui::views::TrackProgressView;
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{define_class, sel, AnyThread, DeclaredClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSControlStateValueOff, NSControlStateValueOn, NSEvent,
    NSEventMask, NSEventModifierFlags, NSEventType, NSImage, NSMenu, NSMenuItem, NSPopover,
    NSPopoverBehavior, NSPopoverDelegate, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
    NSView,
};
use objc2_core_foundation::{CGPoint, CGSize};
use objc2_foundation::{
    NSData, NSDictionary, NSDistributedNotificationCenter, NSNotification, NSNumber, NSRectEdge,
    NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer,
};
use std::cell::{OnceCell, RefCell};
use std::ptr::NonNull;
use std::sync::Mutex;

struct ArtworkPayload {
    track_id: String,
    bytes: Vec<u8>,
    position_secs: Option<f64>,
}

/// Thread-safe mailbox for delivering async background query/artwork/device results to the main thread.
static PENDING_BOOTSTRAP: Mutex<Option<TrackInfo>> = Mutex::new(None);
static PENDING_ARTWORK: Mutex<Option<ArtworkPayload>> = Mutex::new(None);
static PENDING_DEVICE: Mutex<Option<PlaybackDevice>> = Mutex::new(None);

thread_local! {
    static MAIN_DELEGATE: RefCell<Option<Retained<AppDelegate>>> = const { RefCell::new(None) };
}

struct RuntimeState {
    config: AppConfig,
    track: TrackInfo,
    artwork_track_id: String,
    artwork_image: Option<Retained<NSImage>>,
    last_bar_render: Option<(PlayerState, PlaybackDevice, Option<String>, BarWidth)>,
    progress_timer: Option<Retained<NSTimer>>,
    global_monitor: Option<Retained<AnyObject>>,
}

pub struct AppDelegateIvars {
    state: RefCell<RuntimeState>,
    status_item: OnceCell<Retained<NSStatusItem>>,
    assets: OnceCell<StatusBarAssets>,
    popover: OnceCell<Retained<NSPopover>>,
    popover_content: OnceCell<PopoverContent>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = AppDelegateIvars]
    pub struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            self.setup_ui();
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            self.stop_progress_timer();
            self.remove_global_monitor();
            let center = NSDistributedNotificationCenter::defaultCenter();
            // SAFETY: `self` was registered as an observer in `setup_ui`.
            unsafe {
                center.removeObserver_name_object(
                    self,
                    Some(&NSString::from_str("com.spotify.client.PlaybackStateChanged")),
                    None,
                );
            }
            MAIN_DELEGATE.with(|cell| {
                *cell.borrow_mut() = None;
            });
        }
    }

    unsafe impl NSPopoverDelegate for AppDelegate {
        #[unsafe(method(popoverDidClose:))]
        fn popover_did_close(&self, _notification: &NSNotification) {
            self.stop_progress_timer();
            self.remove_global_monitor();
        }
    }

    impl AppDelegate {
        #[unsafe(method(spotifyStateChanged:))]
        fn spotify_state_changed(&self, notification: &NSNotification) {
            self.handle_spotify_notification(notification);
        }

        #[unsafe(method(progressTick:))]
        fn progress_tick(&self, _timer: Option<&NSTimer>) {
            let mut st = self.ivars().state.borrow_mut();
            if st.track.state == PlayerState::Playing && st.track.duration_secs > 0.0 {
                st.track.position_secs =
                    (st.track.position_secs + 1.0).min(st.track.duration_secs);
                if let Some(content) = self.ivars().popover_content.get() {
                    content.update_progress(&st.track);
                }
            }
        }

        #[unsafe(method(statusItemClicked:))]
        fn status_item_clicked(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            let app = NSApplication::sharedApplication(mtm);
            let current_event = app.currentEvent();

            let is_right_click = current_event
                .as_ref()
                .is_some_and(|ev| ev.r#type() == NSEventType::RightMouseUp);
            let is_option_click = current_event
                .as_ref()
                .is_some_and(|ev| ev.modifierFlags().contains(NSEventModifierFlags::Option));

            if is_option_click {
                // Quick power-user shortcut: Option-click toggles Play/Pause without opening popover.
                spotify_command("playpause");
                return;
            }

            if is_right_click {
                self.close_popover();
                if let Some(button) = self
                    .ivars()
                    .status_item
                    .get()
                    .and_then(|item| item.button(mtm))
                {
                    let origin = CGPoint::new(0.0, button.bounds().size.height + 4.0);
                    self.show_options_menu(mtm, &button, origin, true);
                }
            } else {
                self.toggle_popover();
            }
        }

        #[unsafe(method(openDisplayMenu:))]
        fn open_display_menu(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            let Some(content) = self.ivars().popover_content.get() else {
                return;
            };
            let btn = &content.display_button;
            let origin = CGPoint::new(0.0, btn.bounds().size.height + 4.0);
            self.show_options_menu(mtm, btn, origin, false);
        }

        #[unsafe(method(togglePlayPause:))]
        fn toggle_play_pause(&self, _sender: Option<&AnyObject>) {
            if !self.ivars().state.borrow().track.is_active() {
                open_spotify();
                return;
            }
            spotify_command("playpause");
        }

        #[unsafe(method(nextTrack:))]
        fn next_track(&self, _sender: Option<&AnyObject>) {
            spotify_command("next track");
        }

        #[unsafe(method(prevTrack:))]
        fn prev_track(&self, _sender: Option<&AnyObject>) {
            spotify_command("previous track");
        }

        #[unsafe(method(seekTrack:))]
        fn seek_track(&self, sender: Option<&TrackProgressView>) {
            let Some(bar) = sender else { return };
            let frac = bar.clicked_fraction();
            let target_pos = {
                let mut st = self.ivars().state.borrow_mut();
                if st.track.duration_secs <= 0.1 {
                    return;
                }
                let pos = (st.track.duration_secs * frac).clamp(0.0, st.track.duration_secs);
                st.track.position_secs = pos;
                if let Some(content) = self.ivars().popover_content.get() {
                    content.update_progress(&st.track);
                }
                pos
            };
            spotify_seek(target_pos);
        }

        #[unsafe(method(openSpotifyApp:))]
        fn open_spotify_app(&self, _sender: Option<&AnyObject>) {
            self.close_popover();
            open_spotify();
        }

        #[unsafe(method(selectFormatFromMenu:))]
        fn select_format_from_menu(&self, sender: Option<&NSMenuItem>) {
            let Some(item) = sender else { return };
            let fmt = BarFormat::from_index(item.tag());
            {
                let mut st = self.ivars().state.borrow_mut();
                st.config.format = fmt;
                st.config.save();
            }
            self.redraw_status_bar();
        }

        #[unsafe(method(selectWidthFromMenu:))]
        fn select_width_from_menu(&self, sender: Option<&NSMenuItem>) {
            let Some(item) = sender else { return };
            let width = BarWidth::from_index(item.tag());
            {
                let mut st = self.ivars().state.borrow_mut();
                st.config.width = width;
                st.config.save();
            }
            self.redraw_status_bar();
        }

        #[unsafe(method(toggleHidePaused:))]
        fn toggle_hide_paused(&self, _sender: Option<&AnyObject>) {
            {
                let mut st = self.ivars().state.borrow_mut();
                st.config.hide_when_paused = !st.config.hide_when_paused;
                st.config.save();
            }
            self.redraw_status_bar();
        }

        #[unsafe(method(toggleShowDevice:))]
        fn toggle_show_device(&self, _sender: Option<&AnyObject>) {
            {
                let mut st = self.ivars().state.borrow_mut();
                st.config.show_device_text = !st.config.show_device_text;
                st.config.save();
            }
            self.redraw_status_bar();
        }

        #[unsafe(method(toggleLogin:))]
        fn toggle_login(&self, _sender: Option<&AnyObject>) {
            let next = !is_launch_at_login_enabled();
            let _ = set_launch_at_login(next);
            if let Some(content) = self.ivars().popover_content.get() {
                content.sync_login_button(is_launch_at_login_enabled());
            }
        }

        #[unsafe(method(quitApp:))]
        fn quit_app(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            let app = NSApplication::sharedApplication(mtm);
            app.terminate(None);
        }
    }
);

impl AppDelegate {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let config = AppConfig::load();
        let this = mtm.alloc::<Self>().set_ivars(AppDelegateIvars {
            state: RefCell::new(RuntimeState {
                config,
                track: TrackInfo::default(),
                artwork_track_id: String::new(),
                artwork_image: None,
                last_bar_render: None,
                progress_timer: None,
                global_monitor: None,
            }),
            status_item: OnceCell::new(),
            assets: OnceCell::new(),
            popover: OnceCell::new(),
            popover_content: OnceCell::new(),
        });
        // SAFETY: `NSObject::init` is the designated initializer of `NSObject`.
        let delegate: Retained<Self> = unsafe { objc2::msg_send![super(this), init] };
        MAIN_DELEGATE.with(|cell| {
            *cell.borrow_mut() = Some(delegate.clone());
        });
        delegate
    }

    fn setup_ui(&self) {
        let mtm = MainThreadMarker::from(self);

        let status_bar = NSStatusBar::systemStatusBar();
        let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);
        if let Some(button) = status_item.button(mtm) {
            // SAFETY: `self` lives for the app lifetime and implements `statusItemClicked:`.
            unsafe {
                button.setTarget(Some(self));
                button.setAction(Some(sel!(statusItemClicked:)));
            }
            button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
        }

        let assets = StatusBarAssets::new();
        let _ = self.ivars().status_item.set(status_item);
        let _ = self.ivars().assets.set(assets);
        self.redraw_status_bar();

        // Subscribe to Spotify's native macOS distributed notification for instant,
        // 100% event-driven track & playback updates with ZERO background polling.
        let center = NSDistributedNotificationCenter::defaultCenter();
        // SAFETY: `self` lives for the app lifetime, unregisters in `will_terminate`,
        // and implements `spotifyStateChanged:`.
        unsafe {
            center.addObserver_selector_name_object(
                self,
                sel!(spotifyStateChanged:),
                Some(&NSString::from_str("com.spotify.client.PlaybackStateChanged")),
                None,
            );
        }

        // One-shot async bootstrap so if Spotify is already playing when Cue starts,
        // the track appears immediately without waiting for the next song change.
        self.spawn_bootstrap_query();
    }

    fn ensure_popover_initialized(&self, mtm: MainThreadMarker) {
        if self.ivars().popover.get().is_some() {
            return;
        }
        let target: Retained<AnyObject> = self.retain().into_super().into_super();
        let content = PopoverContent::new(mtm, target);
        let popover = NSPopover::new(mtm);
        popover.setContentSize(CGSize::new(POPOVER_WIDTH, POPOVER_HEIGHT));
        popover.setBehavior(NSPopoverBehavior::Transient);
        popover.setAnimates(true);
        popover.setContentViewController(Some(&content.controller));
        popover.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(self)));

        let _ = self.ivars().popover.set(popover);
        let _ = self.ivars().popover_content.set(content);
    }

    fn spawn_bootstrap_query(&self) {
        std::thread::spawn(|| {
            let mut track = query_spotify();
            track.device = detect_spotify_device(track.state == PlayerState::Playing);
            let art_bytes = if !track.artwork_url.is_empty() {
                fetch_artwork_bytes(&track.artwork_url)
            } else {
                None
            };
            let track_id = track.track_id.clone();
            if let Ok(mut slot) = PENDING_BOOTSTRAP.lock() {
                *slot = Some(track);
            }
            if let Some(bytes) = art_bytes
                && let Ok(mut art_slot) = PENDING_ARTWORK.lock()
            {
                *art_slot = Some(ArtworkPayload {
                    track_id,
                    bytes,
                    position_secs: None,
                });
            }
            DispatchQueue::main().exec_async(|| {
                MAIN_DELEGATE.with(|cell| {
                    if let Some(ref delegate) = *cell.borrow() {
                        delegate.drain_background_updates();
                    }
                });
            });
        });
    }

    /// Re-checks CoreAudio output state after a brief settle delay so starting playback
    /// on this MacBook never briefly misreports as Remote while the audio stream spins up.
    fn spawn_delayed_device_check(&self) {
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(350));
            let dev = detect_spotify_device(true);
            if let Ok(mut slot) = PENDING_DEVICE.lock() {
                *slot = Some(dev);
            }
            DispatchQueue::main().exec_async(|| {
                MAIN_DELEGATE.with(|cell| {
                    if let Some(ref delegate) = *cell.borrow() {
                        delegate.drain_background_updates();
                    }
                });
            });
        });
    }

    fn spawn_artwork_and_position_fetch(&self, expected_track_id: String, need_artwork: bool) {
        std::thread::spawn(move || {
            let Some((track_id, artwork_url, pos)) = query_artwork_url_and_position() else {
                return;
            };
            if !expected_track_id.is_empty() && track_id != expected_track_id {
                return;
            }
            let bytes = if need_artwork && !artwork_url.is_empty() {
                fetch_artwork_bytes(&artwork_url).unwrap_or_default()
            } else {
                Vec::new()
            };
            if let Ok(mut art_slot) = PENDING_ARTWORK.lock() {
                *art_slot = Some(ArtworkPayload {
                    track_id,
                    bytes,
                    position_secs: Some(pos),
                });
            }
            DispatchQueue::main().exec_async(|| {
                MAIN_DELEGATE.with(|cell| {
                    if let Some(ref delegate) = *cell.borrow() {
                        delegate.drain_background_updates();
                    }
                });
            });
        });
    }

    fn drain_background_updates(&self) {
        let mut changed = false;

        if let Ok(mut slot) = PENDING_BOOTSTRAP.lock()
            && let Some(track) = slot.take()
        {
            let mut st = self.ivars().state.borrow_mut();
            if track.track_id != st.artwork_track_id {
                st.artwork_image = None;
            }
            st.track = track;
            changed = true;
        }

        if let Ok(mut art_slot) = PENDING_ARTWORK.lock()
            && let Some(ArtworkPayload {
                track_id,
                bytes,
                position_secs: maybe_pos,
            }) = art_slot.take()
        {
            let mut st = self.ivars().state.borrow_mut();
            if st.track.track_id == track_id || st.track.track_id.is_empty() {
                if let Some(pos) = maybe_pos {
                    st.track.position_secs = pos;
                }
                if !bytes.is_empty()
                    && let Some(img) = ns_image_from_bytes(&bytes)
                {
                    st.artwork_track_id = track_id;
                    st.artwork_image = Some(img);
                }
                changed = true;
            }
        }

        if let Ok(mut dev_slot) = PENDING_DEVICE.lock()
            && let Some(dev) = dev_slot.take()
        {
            let mut st = self.ivars().state.borrow_mut();
            if st.track.state == PlayerState::Playing && st.track.device != dev {
                st.track.device = dev;
                changed = true;
            }
        }

        if changed {
            self.redraw_status_bar();
            if self.is_popover_shown() {
                self.redraw_popover();
                self.sync_progress_timer();
            }
        }
    }

    fn handle_spotify_notification(&self, notification: &NSNotification) {
        let Some(info) = notification.userInfo() else {
            return;
        };

        let player_state_str = dict_string(&info, "Player State").unwrap_or_default();
        let state = PlayerState::parse(&player_state_str);

        if state == PlayerState::Stopped {
            {
                let mut st = self.ivars().state.borrow_mut();
                st.track = TrackInfo::default();
                st.artwork_track_id.clear();
                st.artwork_image = None;
            }
            self.stop_progress_timer();
            self.redraw_status_bar();
            if self.is_popover_shown() {
                self.redraw_popover();
            }
            return;
        }

        let track_id = dict_string(&info, "Track ID").unwrap_or_default();
        let title = dict_string(&info, "Name").unwrap_or_default();
        let artist = dict_string(&info, "Artist").unwrap_or_default();
        let album = dict_string(&info, "Album").unwrap_or_default();
        let raw_dur = dict_f64(&info, "Duration").unwrap_or(0.0);
        let duration_secs = if raw_dur > 10_000.0 {
            raw_dur / 1000.0
        } else {
            raw_dur
        };
        let position_secs = dict_f64(&info, "Playback Position").unwrap_or(0.0);

        let track_changed = {
            let mut st = self.ivars().state.borrow_mut();
            let changed = !track_id.is_empty() && track_id != st.artwork_track_id;
            if changed {
                st.artwork_image = None;
            }
            let device = if state == PlayerState::Playing {
                detect_spotify_device(true)
            } else {
                st.track.device.clone()
            };
            st.track = TrackInfo {
                state,
                track_id: track_id.clone(),
                title,
                artist,
                album,
                artwork_url: String::new(),
                duration_secs: duration_secs.max(0.0),
                position_secs: position_secs.max(0.0),
                device,
            };
            changed
        };

        if state == PlayerState::Playing {
            self.spawn_delayed_device_check();
        }

        self.redraw_status_bar();
        if self.is_popover_shown() {
            self.redraw_popover();
            self.sync_progress_timer();
            if track_changed {
                self.spawn_artwork_and_position_fetch(track_id, true);
            }
        } else if track_changed {
            // Defer artwork download until the user actually opens the popover — zero wasted
            // network/CPU while listening in the background!
        }
    }

    fn is_popover_shown(&self) -> bool {
        self.ivars().popover.get().is_some_and(|p| p.isShown())
    }

    fn redraw_status_bar(&self) {
        let mtm = MainThreadMarker::from(self);
        let (Some(item), Some(assets)) = (self.ivars().status_item.get(), self.ivars().assets.get())
        else {
            return;
        };
        let Some(button) = item.button(mtm) else {
            return;
        };

        let mut st = self.ivars().state.borrow_mut();
        let state = st.track.state;
        let device = st.track.device.clone();
        let width = st.config.width;
        let text = st.track.format_status_bar(st.config);
        let tooltip = st.track.format_tooltip();

        // Skip AppKit/WindowServer compositing if status bar output hasn't changed.
        if let Some((prev_state, ref prev_dev, ref prev_text, prev_width)) = st.last_bar_render
            && prev_state == state
            && prev_dev == &device
            && prev_text == &text
            && prev_width == width
        {
            return;
        }

        assets.apply(
            &button,
            state,
            &device,
            text.as_deref(),
            width.max_points(),
            tooltip.as_deref(),
        );
        st.last_bar_render = Some((state, device, text, width));
    }

    fn redraw_popover(&self) {
        let Some(content) = self.ivars().popover_content.get() else {
            return;
        };
        let st = self.ivars().state.borrow();
        content.update(&st.track, st.artwork_image.clone());
    }

    fn sync_progress_timer(&self) {
        let should_run = self.is_popover_shown()
            && self.ivars().state.borrow().track.state == PlayerState::Playing;
        if !should_run {
            self.stop_progress_timer();
            return;
        }
        if self.ivars().state.borrow().progress_timer.is_some() {
            return;
        }
        // SAFETY: `self` lives for the app lifetime and implements `progressTick:`.
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                1.0,
                self,
                sel!(progressTick:),
                None,
                true,
            )
        };
        timer.setTolerance(0.25);
        let run_loop = NSRunLoop::mainRunLoop();
        // SAFETY: `NSRunLoopCommonModes` is a Foundation static constant.
        unsafe {
            run_loop.addTimer_forMode(&timer, NSRunLoopCommonModes);
        }
        self.ivars().state.borrow_mut().progress_timer = Some(timer);
    }

    fn stop_progress_timer(&self) {
        if let Some(timer) = self.ivars().state.borrow_mut().progress_timer.take() {
            timer.invalidate();
        }
    }

    fn toggle_popover(&self) {
        if self.is_popover_shown() {
            self.close_popover();
            return;
        }

        let mtm = MainThreadMarker::from(self);
        self.ensure_popover_initialized(mtm);
        let (Some(popover), Some(item)) =
            (self.ivars().popover.get(), self.ivars().status_item.get())
        else {
            return;
        };
        let Some(button) = item.button(mtm) else {
            return;
        };

        {
            let mut st = self.ivars().state.borrow_mut();
            if st.track.state == PlayerState::Playing {
                st.track.device = detect_spotify_device(true);
            }
        }
        self.redraw_status_bar();
        self.redraw_popover();
        if let Some(content) = self.ivars().popover_content.get() {
            content.sync_login_button(is_launch_at_login_enabled());
        }

        popover.showRelativeToRect_ofView_preferredEdge(button.bounds(), &button, NSRectEdge::MinY);
        self.install_global_monitor();
        self.sync_progress_timer();

        // Sync fresh playback position (and fetch artwork lazily if not cached for this track yet).
        let (track_id, need_artwork, active) = {
            let st = self.ivars().state.borrow();
            (
                st.track.track_id.clone(),
                st.artwork_image.is_none() || st.artwork_track_id != st.track.track_id,
                st.track.is_active(),
            )
        };
        if active {
            self.spawn_artwork_and_position_fetch(track_id, need_artwork);
        } else {
            self.spawn_bootstrap_query();
        }
    }

    fn close_popover(&self) {
        if let Some(popover) = self.ivars().popover.get()
            && popover.isShown()
        {
            // SAFETY: `performClose:` with `None` sender is safe on the main thread when shown.
            unsafe {
                popover.performClose(None);
            }
        }
        self.stop_progress_timer();
        self.remove_global_monitor();
    }

    fn install_global_monitor(&self) {
        self.remove_global_monitor();
        let Some(popover) = self.ivars().popover.get().cloned() else {
            return;
        };
        let mask = NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown;
        let handler = RcBlock::new(move |_event: NonNull<NSEvent>| {
            if popover.isShown() {
                // SAFETY: Global monitors execute on the main thread; closing our shown popover is safe.
                unsafe {
                    popover.performClose(None);
                }
            }
        });
        let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &handler);
        self.ivars().state.borrow_mut().global_monitor = monitor;
    }

    fn remove_global_monitor(&self) {
        if let Some(monitor) = self.ivars().state.borrow_mut().global_monitor.take() {
            // SAFETY: `monitor` is the exact token returned by `addGlobalMonitorForEventsMatchingMask_handler`.
            unsafe {
                NSEvent::removeMonitor(&monitor);
            }
        }
    }

    fn show_options_menu(
        &self,
        mtm: MainThreadMarker,
        anchor: &NSView,
        origin: CGPoint,
        include_controls: bool,
    ) {
        let (cfg, is_playing) = {
            let st = self.ivars().state.borrow();
            (st.config, st.track.state == PlayerState::Playing)
        };
        let menu = NSMenu::new(mtm);

        if include_controls {
            let play_label = if is_playing { "Pause" } else { "Play" };
            menu.addItem(&make_menu_item(
                mtm,
                play_label,
                sel!(togglePlayPause:),
                self,
                0,
                false,
            ));
            menu.addItem(&make_menu_item(
                mtm,
                "Next Track",
                sel!(nextTrack:),
                self,
                0,
                false,
            ));
            menu.addItem(&make_menu_item(
                mtm,
                "Previous Track",
                sel!(prevTrack:),
                self,
                0,
                false,
            ));
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }

        menu.addItem(&make_section_header(mtm, "Status Bar Format"));
        for fmt in BarFormat::ALL {
            menu.addItem(&make_menu_item(
                mtm,
                fmt.menu_label(),
                sel!(selectFormatFromMenu:),
                self,
                fmt.index(),
                cfg.format == fmt,
            ));
        }

        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&make_section_header(mtm, "Max Length"));
        for width in BarWidth::ALL {
            menu.addItem(&make_menu_item(
                mtm,
                width.menu_label(),
                sel!(selectWidthFromMenu:),
                self,
                width.index(),
                cfg.width == width,
            ));
        }

        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&make_menu_item(
            mtm,
            "Show Device Name in Bar",
            sel!(toggleShowDevice:),
            self,
            0,
            cfg.show_device_text,
        ));
        menu.addItem(&make_menu_item(
            mtm,
            "Hide Text When Paused",
            sel!(toggleHidePaused:),
            self,
            0,
            cfg.hide_when_paused,
        ));
        menu.addItem(&make_menu_item(
            mtm,
            "Launch at Login",
            sel!(toggleLogin:),
            self,
            0,
            is_launch_at_login_enabled(),
        ));

        if include_controls {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            menu.addItem(&make_menu_item(
                mtm,
                "Open Spotify",
                sel!(openSpotifyApp:),
                self,
                0,
                false,
            ));
            menu.addItem(&make_menu_item(
                mtm,
                "Quit Cue",
                sel!(quitApp:),
                self,
                0,
                false,
            ));
        }

        menu.popUpMenuPositioningItem_atLocation_inView(None, origin, Some(anchor));
    }
}

fn dict_string(dict: &NSDictionary<AnyObject, AnyObject>, key: &str) -> Option<String> {
    let ns_key = NSString::from_str(key);
    let obj = dict.objectForKey(&ns_key)?;
    let s = obj.downcast::<NSString>().ok()?;
    Some(s.to_string())
}

fn dict_f64(dict: &NSDictionary<AnyObject, AnyObject>, key: &str) -> Option<f64> {
    let ns_key = NSString::from_str(key);
    let obj = dict.objectForKey(&ns_key)?;
    if let Ok(num) = obj.clone().downcast::<NSNumber>() {
        let v = num.doubleValue();
        return v.is_finite().then_some(v);
    }
    if let Ok(s) = obj.downcast::<NSString>() {
        let v = s.to_string().trim().replace(',', ".").parse::<f64>().ok()?;
        return v.is_finite().then_some(v);
    }
    None
}

fn ns_image_from_bytes(bytes: &[u8]) -> Option<Retained<NSImage>> {
    if bytes.is_empty() {
        return None;
    }
    // SAFETY: `bytes.as_ptr()` is valid for `bytes.len()` bytes; `dataWithBytes:length:` copies them.
    let data = unsafe { NSData::dataWithBytes_length(bytes.as_ptr().cast(), bytes.len()) };
    NSImage::initWithData(NSImage::alloc(), &data)
}

fn make_section_header(mtm: MainThreadMarker, title: &str) -> Retained<NSMenuItem> {
    let ns_title = NSString::from_str(title);
    let empty_key = NSString::from_str("");
    // SAFETY: `NSMenuItem` init with nil action creates a disabled section header item.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc(), &ns_title, None, &empty_key)
    };
    item.setEnabled(false);
    item
}

fn make_menu_item(
    mtm: MainThreadMarker,
    title: &str,
    action: objc2::runtime::Sel,
    target: &AppDelegate,
    tag: isize,
    checked: bool,
) -> Retained<NSMenuItem> {
    let ns_title = NSString::from_str(title);
    let empty_key = NSString::from_str("");
    // SAFETY: `target` stays alive for the app lifetime and implements `action`.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &ns_title,
            Some(action),
            &empty_key,
        )
    };
    // SAFETY: `target` is valid and retained as the app delegate.
    unsafe {
        item.setTarget(Some(target));
    }
    item.setTag(tag);
    item.setState(if checked {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    item
}
