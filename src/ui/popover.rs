use crate::spotify::{format_mm_ss, PlayerState, TrackInfo};
use crate::ui::views::{
    CueLogoView, FlippedView, GlassCardView, HoverPillButton, RoundedArtworkView, StatePillView,
    TrackProgressView,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{sel, AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSCellImagePosition, NSColor, NSFont, NSFontAttributeName, NSFontWeightBold,
    NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName,
    NSImage, NSImageSymbolConfiguration, NSLineBreakMode, NSTextAlignment, NSTextField,
    NSViewController, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSAttributedString, NSDictionary, NSString};

pub const POPOVER_WIDTH: f64 = 308.0;
pub const POPOVER_HEIGHT: f64 = 242.0;

pub struct PopoverContent {
    pub controller: Retained<NSViewController>,
    pub display_button: Retained<HoverPillButton>,
    login_button: Retained<HoverPillButton>,
    state_pill: Retained<StatePillView>,
    state_label: Retained<NSTextField>,
    artwork: Retained<RoundedArtworkView>,
    title_label: Retained<NSTextField>,
    artist_label: Retained<NSTextField>,
    album_label: Retained<NSTextField>,
    progress: Retained<TrackProgressView>,
    elapsed_label: Retained<NSTextField>,
    duration_label: Retained<NSTextField>,
    play_pause_button: Retained<HoverPillButton>,
}

impl PopoverContent {
    pub fn new(mtm: MainThreadMarker, target: Retained<AnyObject>) -> Self {
        let pad = 14.0;
        let card_w = POPOVER_WIDTH - pad * 2.0; // 280pt
        let card_pad = 12.0;
        let card_inner_w = card_w - card_pad * 2.0; // 256pt

        let full_rect = CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(POPOVER_WIDTH, POPOVER_HEIGHT),
        );

        let effect_view = NSVisualEffectView::initWithFrame(mtm.alloc(), full_rect);
        effect_view.setMaterial(NSVisualEffectMaterial::Popover);
        effect_view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        effect_view.setState(NSVisualEffectState::Active);

        let root = FlippedView::new(mtm, full_rect);
        effect_view.addSubview(&root);

        // SAFETY: AppKit static font weight constants.
        let (w_reg, w_med, w_semi, w_bold) = unsafe {
            (
                NSFontWeightRegular,
                NSFontWeightMedium,
                NSFontWeightSemibold,
                NSFontWeightBold,
            )
        };

        let font_app = NSFont::systemFontOfSize_weight(12.5, w_semi);
        let font_pill = NSFont::systemFontOfSize_weight(10.5, w_semi);
        let font_track = NSFont::systemFontOfSize_weight(13.5, w_bold);
        let font_artist = NSFont::systemFontOfSize_weight(12.0, w_med);
        let font_album = NSFont::systemFontOfSize_weight(11.0, w_reg);
        let font_time = NSFont::monospacedDigitSystemFontOfSize_weight(10.0, w_reg);

        // ── 1. Top Title Strip with Cue Logo ─────────────────────────────────
        let logo = CueLogoView::new(
            mtm,
            CGRect::new(CGPoint::new(pad, 12.0), CGSize::new(20.0, 20.0)),
        );
        root.addSubview(&logo);

        let app_title = make_label(
            mtm,
            "Cue",
            CGRect::new(CGPoint::new(pad + 27.0, 13.5), CGSize::new(80.0, 17.0)),
            &font_app,
            &NSColor::labelColor(),
            NSTextAlignment::Left,
        );
        root.addSubview(&app_title);

        let pill_w = 72.0;
        let state_pill = StatePillView::new(
            mtm,
            CGRect::new(
                CGPoint::new(POPOVER_WIDTH - pad - pill_w, 12.0),
                CGSize::new(pill_w, 20.0),
            ),
        );
        let state_label = make_label(
            mtm,
            "Idle",
            CGRect::new(CGPoint::new(17.0, 3.0), CGSize::new(pill_w - 22.0, 14.0)),
            &font_pill,
            &NSColor::secondaryLabelColor(),
            NSTextAlignment::Left,
        );
        state_pill.addSubview(&state_label);
        root.addSubview(&state_pill);

        // ── 2. Now Playing Glass Card ────────────────────────────────────────
        let card = GlassCardView::new(
            mtm,
            CGRect::new(CGPoint::new(pad, 40.0), CGSize::new(card_w, 158.0)),
        );
        root.addSubview(&card);

        let artwork = RoundedArtworkView::new(
            mtm,
            CGRect::new(CGPoint::new(card_pad, 12.0), CGSize::new(64.0, 64.0)),
        );
        card.addSubview(&artwork);

        let text_x = card_pad + 74.0;
        let text_w = card_w - text_x - card_pad;

        let title_label = make_label(
            mtm,
            "Nothing Playing",
            CGRect::new(CGPoint::new(text_x, 16.0), CGSize::new(text_w, 18.0)),
            &font_track,
            &NSColor::labelColor(),
            NSTextAlignment::Left,
        );
        title_label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        card.addSubview(&title_label);

        let artist_label = make_label(
            mtm,
            "Open Spotify to start listening",
            CGRect::new(CGPoint::new(text_x, 37.0), CGSize::new(text_w, 16.0)),
            &font_artist,
            &NSColor::secondaryLabelColor(),
            NSTextAlignment::Left,
        );
        artist_label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        card.addSubview(&artist_label);

        let album_label = make_label(
            mtm,
            "",
            CGRect::new(CGPoint::new(text_x, 56.0), CGSize::new(text_w, 15.0)),
            &font_album,
            &NSColor::tertiaryLabelColor(),
            NSTextAlignment::Left,
        );
        album_label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        card.addSubview(&album_label);

        // Slim click-to-seek progress bar
        let progress = TrackProgressView::new(
            mtm,
            CGRect::new(
                CGPoint::new(card_pad, 85.0),
                CGSize::new(card_inner_w, 12.0),
            ),
            target.clone(),
            sel!(seekTrack:),
        );
        card.addSubview(&progress);

        let elapsed_label = make_label(
            mtm,
            "0:00",
            CGRect::new(CGPoint::new(card_pad, 99.0), CGSize::new(48.0, 13.0)),
            &font_time,
            &NSColor::tertiaryLabelColor(),
            NSTextAlignment::Left,
        );
        card.addSubview(&elapsed_label);

        let duration_label = make_label(
            mtm,
            "0:00",
            CGRect::new(
                CGPoint::new(card_w - card_pad - 48.0, 99.0),
                CGSize::new(48.0, 13.0),
            ),
            &font_time,
            &NSColor::tertiaryLabelColor(),
            NSTextAlignment::Right,
        );
        card.addSubview(&duration_label);

        // Centered Media Transport Controls
        let center_x = card_w * 0.5;
        let ctrl_y = 114.0;

        let prev_btn = make_transport_button(
            mtm,
            CGRect::new(CGPoint::new(center_x - 62.0, ctrl_y + 2.0), CGSize::new(34.0, 30.0)),
            "backward.fill",
            13.5,
            false,
            &target,
            sel!(prevTrack:),
        );
        prev_btn.setToolTip(Some(&NSString::from_str("Previous Track")));
        card.addSubview(&prev_btn);

        let play_pause_button = make_transport_button(
            mtm,
            CGRect::new(CGPoint::new(center_x - 17.0, ctrl_y), CGSize::new(34.0, 34.0)),
            "play.fill",
            15.5,
            true,
            &target,
            sel!(togglePlayPause:),
        );
        play_pause_button.setToolTip(Some(&NSString::from_str("Play / Pause")));
        card.addSubview(&play_pause_button);

        let next_btn = make_transport_button(
            mtm,
            CGRect::new(CGPoint::new(center_x + 28.0, ctrl_y + 2.0), CGSize::new(34.0, 30.0)),
            "forward.fill",
            13.5,
            false,
            &target,
            sel!(nextTrack:),
        );
        next_btn.setToolTip(Some(&NSString::from_str("Next Track")));
        card.addSubview(&next_btn);

        // ── 3. Clean Borderless Hover-Pill Footer ────────────────────────────
        let footer_y = 207.0;
        let footer_h = 26.0;

        let display_button = make_footer_button(
            mtm,
            CGRect::new(CGPoint::new(pad, footer_y), CGSize::new(72.0, footer_h)),
            " Display",
            "slider.horizontal.3",
            false,
            &target,
            sel!(openDisplayMenu:),
        );
        root.addSubview(&display_button);

        let login_button = make_footer_button(
            mtm,
            CGRect::new(
                CGPoint::new(pad + 76.0, footer_y),
                CGSize::new(112.0, footer_h),
            ),
            " Launch at Login",
            "circle",
            false,
            &target,
            sel!(toggleLogin:),
        );
        login_button.setToolTip(Some(&NSString::from_str("Launch Cue automatically at login")));
        root.addSubview(&login_button);

        let spotify_button = make_footer_button(
            mtm,
            CGRect::new(
                CGPoint::new(POPOVER_WIDTH - pad - 86.0, footer_y),
                CGSize::new(28.0, footer_h),
            ),
            "",
            "arrow.up.forward.app",
            false,
            &target,
            sel!(openSpotifyApp:),
        );
        spotify_button.setImagePosition(NSCellImagePosition::ImageOnly);
        spotify_button.setToolTip(Some(&NSString::from_str("Open Spotify")));
        root.addSubview(&spotify_button);

        let quit_button = make_footer_button(
            mtm,
            CGRect::new(
                CGPoint::new(POPOVER_WIDTH - pad - 54.0, footer_y),
                CGSize::new(54.0, footer_h),
            ),
            " Quit",
            "power",
            true,
            &target,
            sel!(quitApp:),
        );
        root.addSubview(&quit_button);

        let controller = NSViewController::new(mtm);
        controller.setView(&effect_view);

        Self {
            controller,
            display_button,
            login_button,
            state_pill,
            state_label,
            artwork,
            title_label,
            artist_label,
            album_label,
            progress,
            elapsed_label,
            duration_label,
            play_pause_button,
        }
    }

    pub fn update(&self, track: &TrackInfo, artwork_image: Option<Retained<NSImage>>) {
        self.state_pill.set_state(track.state);
        let pill_text = if track.state == PlayerState::Playing {
            track
                .device
                .short_label()
                .unwrap_or_else(|| track.state.badge_label())
        } else {
            track.state.badge_label()
        };
        self.state_label
            .setStringValue(&NSString::from_str(pill_text));
        self.state_label.sizeToFit();
        let pill_w = (self.state_label.frame().size.width + 25.0).clamp(54.0, 128.0);
        self.state_pill.setFrame(CGRect::new(
            CGPoint::new(POPOVER_WIDTH - 14.0 - pill_w, 12.0),
            CGSize::new(pill_w, 20.0),
        ));
        self.state_label.setFrame(CGRect::new(
            CGPoint::new(17.0, 3.0),
            CGSize::new(pill_w - 22.0, 14.0),
        ));

        let badge_color = if track.state == PlayerState::Playing {
            NSColor::colorWithSRGBRed_green_blue_alpha(0.11, 0.73, 0.33, 1.0)
        } else {
            NSColor::secondaryLabelColor()
        };
        self.state_label.setTextColor(Some(&badge_color));

        if track.is_active() {
            let ns_title = NSString::from_str(&track.title);
            let ns_artist = NSString::from_str(&track.artist);
            let ns_album = NSString::from_str(&track.album);
            self.title_label.setStringValue(&ns_title);
            self.title_label.setToolTip(Some(&ns_title));
            self.artist_label.setStringValue(&ns_artist);
            self.artist_label.setToolTip(Some(&ns_artist));
            self.album_label.setStringValue(&ns_album);
            self.artwork.set_image(artwork_image);
        } else {
            self.title_label
                .setStringValue(&NSString::from_str("Nothing Playing"));
            self.title_label.setToolTip(None);
            self.artist_label
                .setStringValue(&NSString::from_str("Open Spotify to start listening"));
            self.artist_label.setToolTip(None);
            self.album_label.setStringValue(&NSString::from_str(""));
            self.artwork.set_image(None);
        }

        self.update_progress(track);

        // SAFETY: `NSFontWeightMedium` is an AppKit static constant.
        let w_med = unsafe { NSFontWeightMedium };
        let play_symbol = if track.state == PlayerState::Playing {
            "pause.fill"
        } else {
            "play.fill"
        };
        if let Some(icon) = make_sf_symbol(play_symbol, 15.5, w_med) {
            self.play_pause_button.setImage(Some(&icon));
        }
    }

    pub fn update_progress(&self, track: &TrackInfo) {
        self.progress
            .update(track.progress_fraction(), track.state == PlayerState::Playing);
        self.elapsed_label
            .setStringValue(&NSString::from_str(&format_mm_ss(track.position_secs)));
        self.duration_label
            .setStringValue(&NSString::from_str(&format_mm_ss(track.duration_secs)));
    }

    pub fn sync_login_button(&self, enabled: bool) {
        // SAFETY: AppKit static constants.
        let (w_med, font_key, color_key) = unsafe {
            (
                NSFontWeightMedium,
                NSFontAttributeName,
                NSForegroundColorAttributeName,
            )
        };
        let font = NSFont::systemFontOfSize_weight(11.0, w_med);
        let text_color = if enabled {
            NSColor::labelColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        let icon_tint = if enabled {
            NSColor::colorWithSRGBRed_green_blue_alpha(0.11, 0.73, 0.33, 1.0)
        } else {
            NSColor::tertiaryLabelColor()
        };
        let symbol = if enabled {
            "checkmark.circle.fill"
        } else {
            "circle"
        };
        let attrs = NSDictionary::from_slices(
            &[font_key, color_key],
            &[
                font.as_ref() as &AnyObject,
                text_color.as_ref() as &AnyObject,
            ],
        );
        let ns_title = NSString::from_str(" Launch at Login");
        // SAFETY: `attrs` maps AppKit keys to valid `NSFont` and `NSColor` instances.
        let attr_title = unsafe {
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &ns_title,
                Some(&attrs),
            )
        };
        self.login_button.setAttributedTitle(&attr_title);
        self.login_button.setContentTintColor(Some(&icon_tint));
        if let Some(icon) = make_sf_symbol(symbol, 11.0, w_med) {
            self.login_button.setImage(Some(&icon));
            self.login_button
                .setImagePosition(NSCellImagePosition::ImageLeft);
        }
    }
}

fn make_sf_symbol(name: &str, point_size: f64, weight: f64) -> Option<Retained<NSImage>> {
    let sym = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    )?;
    let cfg = NSImageSymbolConfiguration::configurationWithPointSize_weight(point_size, weight);
    let configured = sym.imageWithSymbolConfiguration(&cfg).unwrap_or(sym);
    configured.setTemplate(true);
    Some(configured)
}

fn make_label(
    mtm: MainThreadMarker,
    text: &str,
    frame: CGRect,
    font: &NSFont,
    color: &NSColor,
    alignment: NSTextAlignment,
) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    field.setFrame(frame);
    field.setFont(Some(font));
    field.setTextColor(Some(color));
    field.setAlignment(alignment);
    field.setDrawsBackground(false);
    field.setBezeled(false);
    field.setEditable(false);
    field.setSelectable(false);
    field
}

fn make_transport_button(
    mtm: MainThreadMarker,
    frame: CGRect,
    symbol: &str,
    point_size: f64,
    primary: bool,
    target: &AnyObject,
    action: Sel,
) -> Retained<HoverPillButton> {
    let btn = HoverPillButton::new(mtm, frame, false, primary, primary);
    // SAFETY: `NSFontWeightMedium` is an AppKit static constant.
    let w_med = unsafe { NSFontWeightMedium };
    if let Some(icon) = make_sf_symbol(symbol, point_size, w_med) {
        btn.setImage(Some(&icon));
        btn.setImagePosition(NSCellImagePosition::ImageOnly);
    }
    let tint = if primary {
        NSColor::labelColor()
    } else {
        NSColor::secondaryLabelColor()
    };
    btn.setContentTintColor(Some(&tint));

    // SAFETY: `target` lives for the app lifetime and implements `action`.
    unsafe {
        btn.setTarget(Some(target));
        btn.setAction(Some(action));
    }
    btn
}

fn make_footer_button(
    mtm: MainThreadMarker,
    frame: CGRect,
    title: &str,
    symbol: &str,
    destructive: bool,
    target: &AnyObject,
    action: Sel,
) -> Retained<HoverPillButton> {
    let btn = HoverPillButton::new(mtm, frame, destructive, false, false);

    // SAFETY: AppKit static constants.
    let (w_med, font_key, color_key) = unsafe {
        (
            NSFontWeightMedium,
            NSFontAttributeName,
            NSForegroundColorAttributeName,
        )
    };
    let font = NSFont::systemFontOfSize_weight(11.0, w_med);
    let tint = NSColor::secondaryLabelColor();
    let attrs = NSDictionary::from_slices(
        &[font_key, color_key],
        &[font.as_ref() as &AnyObject, tint.as_ref() as &AnyObject],
    );
    let ns_title = NSString::from_str(title);
    // SAFETY: `attrs` maps AppKit keys to valid `NSFont` / `NSColor` objects.
    let attr_title = unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &ns_title,
            Some(&attrs),
        )
    };
    btn.setAttributedTitle(&attr_title);
    btn.setContentTintColor(Some(&tint));

    if let Some(icon) = make_sf_symbol(symbol, 11.0, w_med) {
        btn.setImage(Some(&icon));
        btn.setImagePosition(NSCellImagePosition::ImageLeft);
    }

    // SAFETY: `target` stays alive for the application lifetime and implements `action`.
    unsafe {
        btn.setTarget(Some(target));
        btn.setAction(Some(action));
    }
    btn
}
