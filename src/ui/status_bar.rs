use crate::spotify::PlayerState;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::AnyThread;
use objc2_app_kit::{
    NSBezierPath, NSCellImagePosition, NSColor, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSFontWeightRegular, NSForegroundColorAttributeName, NSImage, NSImageSymbolConfiguration,
    NSStatusBarButton,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSAttributedString, NSDictionary, NSString};

/// Cached Retina-crisp menu bar icons and typography so status bar updates never
/// allocate images or look up fonts repeatedly.
pub struct StatusBarAssets {
    icon_playing: Retained<NSImage>,
    icon_paused: Retained<NSImage>,
    icon_idle: Retained<NSImage>,
    attrs_playing: Retained<NSDictionary<NSString, AnyObject>>,
    attrs_paused: Retained<NSDictionary<NSString, AnyObject>>,
}

impl StatusBarAssets {
    pub fn new() -> Self {
        let icon_playing = make_eq_icon(0.11, 0.73, 0.33, 1.0, false);
        let icon_paused = make_eq_icon(0.55, 0.55, 0.58, 0.85, true);
        let icon_idle = make_idle_icon();

        // SAFETY: AppKit static font weight and attribute key constants.
        let (w_med, w_reg, font_key, color_key) = unsafe {
            (
                NSFontWeightMedium,
                NSFontWeightRegular,
                NSFontAttributeName,
                NSForegroundColorAttributeName,
            )
        };

        let font_playing = NSFont::systemFontOfSize_weight(12.0, w_med);
        let font_paused = NSFont::systemFontOfSize_weight(12.0, w_reg);
        let muted = NSColor::secondaryLabelColor();

        let attrs_playing = NSDictionary::from_slices(&[font_key], &[font_playing.as_ref()]);
        let attrs_paused = NSDictionary::from_slices(
            &[font_key, color_key],
            &[
                font_paused.as_ref() as &AnyObject,
                muted.as_ref() as &AnyObject,
            ],
        );

        Self {
            icon_playing,
            icon_paused,
            icon_idle,
            attrs_playing,
            attrs_paused,
        }
    }

    pub fn apply(&self, button: &NSStatusBarButton, state: PlayerState, text: Option<&str>) {
        match (state, text) {
            (PlayerState::Playing, Some(label)) => {
                button.setImage(Some(&self.icon_playing));
                button.setImagePosition(NSCellImagePosition::ImageLeft);
                let title = format!("\u{2009}{label}");
                let attr = make_attr_string(&title, &self.attrs_playing);
                button.setAttributedTitle(&attr);
            }
            (PlayerState::Paused, Some(label)) => {
                button.setImage(Some(&self.icon_paused));
                button.setImagePosition(NSCellImagePosition::ImageLeft);
                let title = format!("\u{2009}{label}");
                let attr = make_attr_string(&title, &self.attrs_paused);
                button.setAttributedTitle(&attr);
            }
            _ => {
                button.setImage(Some(&self.icon_idle));
                button.setImagePosition(NSCellImagePosition::ImageOnly);
                let empty = NSAttributedString::new();
                button.setAttributedTitle(&empty);
            }
        }
    }
}

fn make_attr_string(
    text: &str,
    attrs: &NSDictionary<NSString, AnyObject>,
) -> Retained<NSAttributedString> {
    let ns_text = NSString::from_str(text);
    // SAFETY: `attrs` maps AppKit attribute keys to valid `NSFont` / `NSColor` objects.
    unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &ns_text,
            Some(attrs),
        )
    }
}

/// Crisp 3-bar minimal audio glyph (Spotify green when playing, template gray when paused).
fn make_eq_icon(r: f64, g: f64, b: f64, a: f64, template: bool) -> Retained<NSImage> {
    let size = CGSize::new(11.0, 12.0);
    let block = RcBlock::new(move |_rect: CGRect| -> Bool {
        let color = if template {
            NSColor::blackColor()
        } else {
            NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, a)
        };
        color.setFill();

        // Three optically balanced vertical rounded bars
        let bars = [
            (1.0_f64, 2.5_f64, 2.0_f64, 5.5_f64),
            (4.5_f64, 1.5_f64, 2.0_f64, 9.0_f64),
            (8.0_f64, 3.0_f64, 2.0_f64, 6.5_f64),
        ];
        for (x, y, w, h) in bars {
            let rect = CGRect::new(CGPoint::new(x, y), CGSize::new(w, h));
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, 1.0, 1.0).fill();
        }
        Bool::YES
    });

    let image = NSImage::imageWithSize_flipped_drawingHandler(size, false, &block);
    image.setTemplate(template);
    image
}

fn make_idle_icon() -> Retained<NSImage> {
    // SAFETY: `NSFontWeightMedium` is an AppKit static constant.
    let weight = unsafe { NSFontWeightMedium };
    if let Some(sym) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str("music.note"),
        None,
    ) {
        let cfg = NSImageSymbolConfiguration::configurationWithPointSize_weight(12.0, weight);
        let configured = sym.imageWithSymbolConfiguration(&cfg).unwrap_or(sym);
        configured.setTemplate(true);
        return configured;
    }
    make_eq_icon(0.5, 0.5, 0.5, 1.0, true)
}
