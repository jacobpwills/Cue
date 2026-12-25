use crate::spotify::PlayerState;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{define_class, msg_send, AnyThread, DeclaredClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBezierPath, NSButton, NSColor, NSCompositingOperation, NSEvent, NSGradient, NSImage,
    NSImageSymbolConfiguration, NSTrackingArea, NSTrackingAreaOptions, NSView,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSString;
use std::cell::{Cell, RefCell};

// ---------------------------------------------------------------------------
// FlippedView: top-left coordinate origin container
// ---------------------------------------------------------------------------

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl FlippedView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

// ---------------------------------------------------------------------------
// GlassCardView: macOS Control-Center frosted card with hairline border
// ---------------------------------------------------------------------------

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct GlassCardView;

    impl GlassCardView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let bounds = self.bounds();
            let inset = CGRect::new(
                CGPoint::new(0.5, 0.5),
                CGSize::new(
                    (bounds.size.width - 1.0).max(1.0),
                    (bounds.size.height - 1.0).max(1.0),
                ),
            );
            let card = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(inset, 12.0, 12.0);
            NSColor::controlBackgroundColor()
                .colorWithAlphaComponent(0.32)
                .setFill();
            card.fill();

            NSColor::labelColor()
                .colorWithAlphaComponent(0.085)
                .setStroke();
            card.setLineWidth(0.75);
            card.stroke();
        }
    }
);

impl GlassCardView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

// ---------------------------------------------------------------------------
// CueLogoView: minimal geometric squircle logo with emerald soundwave & dot
// ---------------------------------------------------------------------------

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct CueLogoView;

    impl CueLogoView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let bounds = self.bounds();
            let w = bounds.size.width;
            let h = bounds.size.height;
            let r = w * 0.24;

            let inset = CGRect::new(
                CGPoint::new(0.5, 0.5),
                CGSize::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
            );
            let squircle = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(inset, r, r);

            let top = NSColor::colorWithSRGBRed_green_blue_alpha(0.14, 0.17, 0.16, 1.0);
            let bot = NSColor::colorWithSRGBRed_green_blue_alpha(0.07, 0.09, 0.08, 1.0);
            if let Some(grad) =
                NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &top, &bot)
            {
                grad.drawInBezierPath_angle(&squircle, 270.0);
            }

            NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.16).setStroke();
            squircle.setLineWidth(0.75);
            squircle.stroke();

            // Minimal 3-bar soundwave in vibrant Spotify emerald + bright white center bar
            let bar_w = (w * 0.13).max(2.0);
            let bar_r = bar_w * 0.5;
            let gap = w * 0.095;
            let total_bars_w = bar_w * 3.0 + gap * 2.0;
            let start_x = (w - total_bars_w) * 0.5;

            let specs = [
                (0.32_f64, (0.11, 0.78, 0.38, 0.92)),
                (0.54_f64, (0.30, 0.92, 0.56, 1.0)),
                (0.38_f64, (1.0, 1.0, 1.0, 0.85)),
            ];
            for (idx, (frac_h, (cr, cg, cb, ca))) in specs.iter().enumerate() {
                let bh = h * frac_h;
                let bx = start_x + (idx as f64) * (bar_w + gap);
                let by = (h - bh) * 0.5;
                NSColor::colorWithSRGBRed_green_blue_alpha(*cr, *cg, *cb, *ca).setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                    CGRect::new(CGPoint::new(bx, by), CGSize::new(bar_w, bh)),
                    bar_r,
                    bar_r,
                )
                .fill();
            }
        }
    }
);

impl CueLogoView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

// ---------------------------------------------------------------------------
// StatePillView: soft tinted playback status capsule
// ---------------------------------------------------------------------------

pub struct StatePillIvars {
    state: Cell<PlayerState>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = StatePillIvars]
    pub struct StatePillView;

    impl StatePillView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let bounds = self.bounds();
            let inset = CGRect::new(
                CGPoint::new(0.5, 0.5),
                CGSize::new(
                    (bounds.size.width - 1.0).max(1.0),
                    (bounds.size.height - 1.0).max(1.0),
                ),
            );
            let radius = inset.size.height * 0.5;
            let pill = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                inset, radius, radius,
            );

            let state = self.ivars().state.get();
            if state == PlayerState::Playing {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.11, 0.73, 0.33, 0.14).setFill();
                pill.fill();
                NSColor::colorWithSRGBRed_green_blue_alpha(0.11, 0.73, 0.33, 0.28).setStroke();
                pill.setLineWidth(0.75);
                pill.stroke();

                let dot_d = 5.5;
                let dot_y = (bounds.size.height - dot_d) * 0.5;
                NSColor::colorWithSRGBRed_green_blue_alpha(0.11, 0.73, 0.33, 0.28).setFill();
                NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                    CGPoint::new(6.5, dot_y - 1.0),
                    CGSize::new(dot_d + 2.0, dot_d + 2.0),
                ))
                .fill();
                NSColor::colorWithSRGBRed_green_blue_alpha(0.11, 0.73, 0.33, 1.0).setFill();
                NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                    CGPoint::new(7.5, dot_y),
                    CGSize::new(dot_d, dot_d),
                ))
                .fill();
            } else {
                NSColor::labelColor()
                    .colorWithAlphaComponent(0.06)
                    .setFill();
                pill.fill();
                NSColor::labelColor()
                    .colorWithAlphaComponent(0.10)
                    .setStroke();
                pill.setLineWidth(0.75);
                pill.stroke();

                let dot_d = 5.0;
                let dot_y = (bounds.size.height - dot_d) * 0.5;
                NSColor::tertiaryLabelColor().setFill();
                NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                    CGPoint::new(7.5, dot_y),
                    CGSize::new(dot_d, dot_d),
                ))
                .fill();
            }
        }
    }
);

impl StatePillView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(StatePillIvars {
            state: Cell::new(PlayerState::Stopped),
        });
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    pub fn set_state(&self, state: PlayerState) {
        self.ivars().state.set(state);
        self.setNeedsDisplay(true);
    }
}

// ---------------------------------------------------------------------------
// RoundedArtworkView: 64x64 rounded album cover with crisp placeholder fallback
// ---------------------------------------------------------------------------

pub struct ArtworkIvars {
    image: RefCell<Option<Retained<NSImage>>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ArtworkIvars]
    pub struct RoundedArtworkView;

    impl RoundedArtworkView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let bounds = self.bounds();
            let clip = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, 9.0, 9.0);

            // Clean neutral placeholder gradient
            let top = NSColor::labelColor().colorWithAlphaComponent(0.08);
            let bot = NSColor::labelColor().colorWithAlphaComponent(0.04);
            if let Some(grad) =
                NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &top, &bot)
            {
                grad.drawInBezierPath_angle(&clip, 270.0);
            }

            if let Some(ref img) = *self.ivars().image.borrow() {
                clip.addClip();
                let zero = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
                img.drawInRect_fromRect_operation_fraction(
                    bounds,
                    zero,
                    NSCompositingOperation::SourceOver,
                    1.0,
                );
            } else if let Some(sym) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str("music.note"),
                None,
            ) {
                let cfg = NSImageSymbolConfiguration::configurationWithPointSize_weight(22.0, 0.0);
                let icon = sym.imageWithSymbolConfiguration(&cfg).unwrap_or(sym);
                let sz = icon.size();
                let dst = CGRect::new(
                    CGPoint::new(
                        (bounds.size.width - sz.width) * 0.5,
                        (bounds.size.height - sz.height) * 0.5,
                    ),
                    sz,
                );
                let zero = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
                icon.drawInRect_fromRect_operation_fraction(
                    dst,
                    zero,
                    NSCompositingOperation::SourceOver,
                    0.35,
                );
            }

            // Crisp translucent inner border
            let border = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                CGRect::new(
                    CGPoint::new(0.5, 0.5),
                    CGSize::new(
                        (bounds.size.width - 1.0).max(1.0),
                        (bounds.size.height - 1.0).max(1.0),
                    ),
                ),
                8.5,
                8.5,
            );
            NSColor::labelColor()
                .colorWithAlphaComponent(0.10)
                .setStroke();
            border.setLineWidth(0.75);
            border.stroke();
        }
    }
);

impl RoundedArtworkView {
    pub fn new(mtm: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ArtworkIvars {
            image: RefCell::new(None),
        });
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    pub fn set_image(&self, img: Option<Retained<NSImage>>) {
        *self.ivars().image.borrow_mut() = img;
        self.setNeedsDisplay(true);
    }
}

// ---------------------------------------------------------------------------
// TrackProgressView: slim 4pt interactive progress bar (click to seek)
// ---------------------------------------------------------------------------

pub struct ProgressIvars {
    fraction: Cell<f64>,
    playing: Cell<bool>,
    hovered: Cell<bool>,
    last_click_fraction: Cell<f64>,
    target: RefCell<Option<Retained<AnyObject>>>,
    action: Cell<Option<Sel>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ProgressIvars]
    pub struct TrackProgressView;

    impl TrackProgressView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: CGRect) {
            let bounds = self.bounds();
            let hovered = self.ivars().hovered.get();
            let bar_h = if hovered { 5.0 } else { 3.5 };
            let bar_y = (bounds.size.height - bar_h) * 0.5;
            let r = bar_h * 0.5;

            let track = CGRect::new(CGPoint::new(0.0, bar_y), CGSize::new(bounds.size.width, bar_h));
            NSColor::labelColor()
                .colorWithAlphaComponent(0.09)
                .setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(track, r, r).fill();

            let frac = self.ivars().fraction.get().clamp(0.0, 1.0);
            if frac > 0.002 {
                let fill_w = (bounds.size.width * frac).max(bar_h).min(bounds.size.width);
                let fill = CGRect::new(CGPoint::new(0.0, bar_y), CGSize::new(fill_w, bar_h));
                if self.ivars().playing.get() {
                    NSColor::colorWithSRGBRed_green_blue_alpha(0.11, 0.73, 0.33, 0.95).setFill();
                } else {
                    NSColor::secondaryLabelColor().setFill();
                }
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(fill, r, r).fill();
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.ivars().hovered.set(true);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().hovered.set(false);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let pt = self.convertPoint_fromView(event.locationInWindow(), None);
            let width = self.bounds().size.width.max(1.0);
            let frac = (pt.x / width).clamp(0.0, 1.0);
            self.ivars().fraction.set(frac);
            self.ivars().last_click_fraction.set(frac);
            self.setNeedsDisplay(true);

            if let (Some(target), Some(sel)) =
                (self.ivars().target.borrow().as_ref(), self.ivars().action.get())
            {
                // SAFETY: `target` is retained and implements `sel` accepting `Option<&Self>`.
                unsafe {
                    let _: () = msg_send![target, performSelector: sel, withObject: self];
                }
            }
        }
    }
);

impl TrackProgressView {
    pub fn new(
        mtm: MainThreadMarker,
        frame: CGRect,
        target: Retained<AnyObject>,
        action: Sel,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ProgressIvars {
            fraction: Cell::new(0.0),
            playing: Cell::new(false),
            hovered: Cell::new(false),
            last_click_fraction: Cell::new(0.0),
            target: RefCell::new(Some(target)),
            action: Cell::new(Some(action)),
        });
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };

        let opts = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveInKeyWindow
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: `view` is a valid owner and `InVisibleRect` auto-tracks bounds.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0)),
                opts,
                Some(&view),
                None,
            )
        };
        view.addTrackingArea(&area);
        view
    }

    pub fn update(&self, fraction: f64, playing: bool) {
        self.ivars().fraction.set(fraction.clamp(0.0, 1.0));
        self.ivars().playing.set(playing);
        self.setNeedsDisplay(true);
    }

    pub fn clicked_fraction(&self) -> f64 {
        self.ivars().last_click_fraction.get()
    }
}

// ---------------------------------------------------------------------------
// HoverPillButton: borderless macOS Control-Center style action button
// ---------------------------------------------------------------------------

pub struct HoverPillIvars {
    hovered: Cell<bool>,
    destructive: Cell<bool>,
    circular: Cell<bool>,
    filled_rest: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = HoverPillIvars]
    pub struct HoverPillButton;

    impl HoverPillButton {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty_rect: CGRect) {
            let hovered = self.ivars().hovered.get();
            let filled_rest = self.ivars().filled_rest.get();

            if hovered || filled_rest {
                let bounds = self.bounds();
                let r = if self.ivars().circular.get() {
                    bounds.size.height * 0.5
                } else {
                    6.5
                };
                let pill = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, r, r);

                if self.ivars().destructive.get() {
                    NSColor::systemRedColor()
                        .colorWithAlphaComponent(0.14)
                        .setFill();
                } else if filled_rest {
                    let alpha = if hovered { 0.16 } else { 0.095 };
                    NSColor::labelColor().colorWithAlphaComponent(alpha).setFill();
                } else {
                    NSColor::labelColor()
                        .colorWithAlphaComponent(0.085)
                        .setFill();
                }
                pill.fill();
            }

            // SAFETY: Calling `super`'s `drawRect:` renders the button's image & attributed title.
            unsafe {
                let _: () = msg_send![super(self), drawRect: dirty_rect];
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.ivars().hovered.set(true);
            NSView::setNeedsDisplay(self, true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().hovered.set(false);
            NSView::setNeedsDisplay(self, true);
        }
    }
);

impl HoverPillButton {
    pub fn new(
        mtm: MainThreadMarker,
        frame: CGRect,
        destructive: bool,
        circular: bool,
        filled_rest: bool,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(HoverPillIvars {
            hovered: Cell::new(false),
            destructive: Cell::new(destructive),
            circular: Cell::new(circular),
            filled_rest: Cell::new(filled_rest),
        });
        // SAFETY: `initWithFrame:` is the designated initializer of `NSButton`.
        let btn: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        btn.setBordered(false);

        let opts = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveInKeyWindow
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: `btn` is a valid owner and `InVisibleRect` auto-tracks bounds.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0)),
                opts,
                Some(&btn),
                None,
            )
        };
        btn.addTrackingArea(&area);
        btn
    }
}
