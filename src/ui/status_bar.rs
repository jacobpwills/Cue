use crate::audio::PlaybackDevice;
use crate::spotify::PlayerState;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::AnyThread;
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing, NSCellImagePosition, NSColor, NSFont, NSFontAttributeName,
    NSFontWeightMedium, NSFontWeightRegular, NSForegroundColorAttributeName, NSImage,
    NSImageSymbolConfiguration, NSStatusBarButton,
};
use objc2_foundation::{NSAttributedString, NSDictionary, NSString};

/// Cached Retina-crisp SF Symbol device icons and typography so status bar updates
/// fit cleanly on notched MacBooks via exact pixel-width measurement.
pub struct StatusBarAssets {
    icon_laptop_playing: Retained<NSImage>,
    icon_headphones_playing: Retained<NSImage>,
    icon_remote_playing: Retained<NSImage>,
    icon_note_playing: Retained<NSImage>,
    icon_laptop_paused: Retained<NSImage>,
    icon_headphones_paused: Retained<NSImage>,
    icon_remote_paused: Retained<NSImage>,
    icon_idle: Retained<NSImage>,
    attrs_playing: Retained<NSDictionary<NSString, AnyObject>>,
    attrs_paused: Retained<NSDictionary<NSString, AnyObject>>,
}

impl StatusBarAssets {
    pub fn new() -> Self {
        let emerald = NSColor::colorWithSRGBRed_green_blue_alpha(0.11, 0.78, 0.36, 1.0);

        let icon_laptop_playing = make_symbol_icon("laptopcomputer", 12.0, Some(&emerald));
        let icon_headphones_playing = make_symbol_icon("headphones", 12.0, Some(&emerald));
        let icon_remote_playing = make_symbol_icon("iphone", 12.0, Some(&emerald));
        let icon_note_playing = make_symbol_icon("music.note", 12.0, Some(&emerald));

        let icon_laptop_paused = make_symbol_icon("laptopcomputer", 12.0, None);
        let icon_headphones_paused = make_symbol_icon("headphones", 12.0, None);
        let icon_remote_paused = make_symbol_icon("iphone", 12.0, None);
        let icon_idle = make_symbol_icon("music.note", 12.0, None);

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
            icon_laptop_playing,
            icon_headphones_playing,
            icon_remote_playing,
            icon_note_playing,
            icon_laptop_paused,
            icon_headphones_paused,
            icon_remote_paused,
            icon_idle,
            attrs_playing,
            attrs_paused,
        }
    }

    pub fn apply(
        &self,
        button: &NSStatusBarButton,
        state: PlayerState,
        device: &PlaybackDevice,
        text: Option<&str>,
        max_points: f64,
        tooltip: Option<&str>,
    ) {
        if let Some(tip) = tooltip {
            button.setToolTip(Some(&NSString::from_str(tip)));
        } else {
            button.setToolTip(None);
        }

        match (state, text) {
            (PlayerState::Playing, Some(label)) => {
                let icon = match device.symbol_name() {
                    "laptopcomputer" => &self.icon_laptop_playing,
                    "headphones" => &self.icon_headphones_playing,
                    "iphone" => &self.icon_remote_playing,
                    _ => &self.icon_note_playing,
                };
                button.setImage(Some(icon));
                button.setImagePosition(NSCellImagePosition::ImageLeft);
                let fitted = fit_to_width(label, max_points, &self.attrs_playing);
                let title = format!("\u{2009}{fitted}");
                let attr = make_attr_string(&title, &self.attrs_playing);
                button.setAttributedTitle(&attr);
            }
            (PlayerState::Paused, Some(label)) => {
                let icon = match device.symbol_name() {
                    "laptopcomputer" => &self.icon_laptop_paused,
                    "headphones" => &self.icon_headphones_paused,
                    "iphone" => &self.icon_remote_paused,
                    _ => &self.icon_idle,
                };
                button.setImage(Some(icon));
                button.setImagePosition(NSCellImagePosition::ImageLeft);
                let fitted = fit_to_width(label, max_points, &self.attrs_paused);
                let title = format!("\u{2009}{fitted}");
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

/// Truncates `text` with `…` by measuring actual rendered AppKit pixel width so wide
/// uppercase titles fit cleanly within `max_points` on notched MacBooks.
fn fit_to_width(
    text: &str,
    max_points: f64,
    attrs: &NSDictionary<NSString, AnyObject>,
) -> String {
    if measure_width(text, attrs) <= max_points {
        return text.to_string();
    }

    let chars: Vec<char> = text.chars().collect();
    let mut lo = 1_usize;
    let mut hi = chars.len();
    let mut best = String::from("…");

    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let mut candidate: String = chars[..mid].iter().collect();
        let trimmed_len = candidate.trim_end().len();
        candidate.truncate(trimmed_len);
        candidate.push('…');

        if measure_width(&candidate, attrs) <= max_points {
            best = candidate;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }

    best
}

fn measure_width(text: &str, attrs: &NSDictionary<NSString, AnyObject>) -> f64 {
    let attr = make_attr_string(text, attrs);
    attr.size().width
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

fn make_symbol_icon(name: &str, point_size: f64, tint: Option<&NSColor>) -> Retained<NSImage> {
    // SAFETY: `NSFontWeightMedium` is an AppKit static constant.
    let weight = unsafe { NSFontWeightMedium };
    let sym = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    )
    .or_else(|| {
        NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str("music.note"),
            None,
        )
    });

    if let Some(sym) = sym {
        let base_cfg = NSImageSymbolConfiguration::configurationWithPointSize_weight(point_size, weight);
        let configured = if let Some(color) = tint {
            let color_cfg = NSImageSymbolConfiguration::configurationWithHierarchicalColor(color);
            let combined = base_cfg.configurationByApplyingConfiguration(&color_cfg);
            let img = sym.imageWithSymbolConfiguration(&combined).unwrap_or(sym);
            img.setTemplate(false);
            img
        } else {
            let img = sym.imageWithSymbolConfiguration(&base_cfg).unwrap_or(sym);
            img.setTemplate(true);
            img
        };
        return configured;
    }

    NSImage::new()
}
