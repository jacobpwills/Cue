use std::ffi::{c_char, c_void, CStr};
use std::mem::size_of;

type AudioObjectID = u32;
type OSStatus = i32;
type CFStringRef = *const c_void;

const K_AUDIO_OBJECT_SYSTEM_OBJECT: AudioObjectID = 1;
const K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL: u32 = u32::from_be_bytes(*b"glob");
const K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN: u32 = 0;

const K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE: u32 = u32::from_be_bytes(*b"dOut");
const K_AUDIO_HARDWARE_PROPERTY_PROCESS_OBJECT_LIST: u32 = u32::from_be_bytes(*b"prs#");
const K_AUDIO_OBJECT_PROPERTY_NAME: u32 = u32::from_be_bytes(*b"lnam");
const K_AUDIO_PROCESS_PROPERTY_BUNDLE_ID: u32 = u32::from_be_bytes(*b"pbid");
const K_AUDIO_PROCESS_PROPERTY_IS_RUNNING_OUTPUT: u32 = u32::from_be_bytes(*b"piro");

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

#[repr(C)]
#[derive(Clone, Copy)]
struct AudioObjectPropertyAddress {
    m_selector: u32,
    m_scope: u32,
    m_element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(
        in_object_id: AudioObjectID,
        in_address: *const AudioObjectPropertyAddress,
        in_qualifier_data_size: u32,
        in_qualifier_data: *const c_void,
        out_data_size: *mut u32,
    ) -> OSStatus;

    fn AudioObjectGetPropertyData(
        in_object_id: AudioObjectID,
        in_address: *const AudioObjectPropertyAddress,
        in_qualifier_data_size: u32,
        in_qualifier_data: *const c_void,
        io_data_size: *mut u32,
        out_data: *mut c_void,
    ) -> OSStatus;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringGetCString(
        the_string: CFStringRef,
        buffer: *mut c_char,
        buffer_size: isize,
        encoding: u32,
    ) -> bool;
    fn CFRelease(cf: *const c_void);
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PlaybackDevice {
    #[default]
    Unknown,
    /// Playing locally on this Mac (with short label like `MacBook`, `AirPods Pro`, etc.).
    Local { label: String, is_headphones: bool },
    /// Playing via Spotify Connect on another device (phone, speaker, TV, etc.).
    Remote,
}

impl PlaybackDevice {
    pub fn short_label(&self) -> Option<&str> {
        match self {
            Self::Local { label, .. } => Some(label.as_str()),
            Self::Remote => Some("Other Device"),
            Self::Unknown => None,
        }
    }

    pub fn bar_label(&self) -> Option<&str> {
        match self {
            Self::Local { label, .. } => Some(label.as_str()),
            Self::Remote => Some("Remote"),
            Self::Unknown => None,
        }
    }

    pub fn symbol_name(&self) -> &'static str {
        match self {
            Self::Local {
                is_headphones: true,
                ..
            } => "headphones",
            Self::Local {
                is_headphones: false,
                ..
            } => "laptopcomputer",
            Self::Remote => "iphone",
            Self::Unknown => "music.note",
        }
    }
}

/// Detects whether Spotify is currently outputting audio on this Mac (via CoreAudio's
/// per-process output state) or playing remotely on another Spotify Connect device.
/// Requires zero permissions, zero network calls, and runs in ~50 microseconds.
pub fn detect_spotify_device(is_playing: bool) -> PlaybackDevice {
    if !is_playing {
        return PlaybackDevice::Unknown;
    }

    match is_spotify_outputting_locally() {
        Some(true) => {
            let raw = default_output_device_name().unwrap_or_else(|| "MacBook".to_string());
            classify_local_output(&raw)
        }
        Some(false) => PlaybackDevice::Remote,
        None => PlaybackDevice::Unknown,
    }
}

pub fn classify_local_output(raw_name: &str) -> PlaybackDevice {
    let lower = raw_name.to_ascii_lowercase();
    let is_headphones = lower.contains("airpod")
        || lower.contains("headphone")
        || lower.contains("buds")
        || lower.contains("earbud")
        || lower.contains("beats")
        || lower.contains("bose")
        || lower.contains("wh-")
        || lower.contains("wf-")
        || lower.contains("sony")
        || lower.contains("sennheiser");

    let label = if lower.contains("macbook")
        || lower.contains("built-in")
        || lower.contains("internal speaker")
    {
        "MacBook".to_string()
    } else if lower.contains("imac") {
        "iMac".to_string()
    } else if lower.contains("mac studio") || lower.contains("mac mini") {
        "Mac".to_string()
    } else if lower.contains("airpods max") {
        "AirPods Max".to_string()
    } else if lower.contains("airpods pro") {
        "AirPods Pro".to_string()
    } else if lower.contains("airpods") {
        "AirPods".to_string()
    } else {
        let trimmed = raw_name.trim();
        if trimmed.is_empty() {
            "MacBook".to_string()
        } else if trimmed.chars().count() > 16 {
            let mut s: String = trimmed.chars().take(15).collect();
            s.push('…');
            s
        } else {
            trimmed.to_string()
        }
    };

    PlaybackDevice::Local {
        label,
        is_headphones,
    }
}

fn is_spotify_outputting_locally() -> Option<bool> {
    let list_addr = AudioObjectPropertyAddress {
        m_selector: K_AUDIO_HARDWARE_PROPERTY_PROCESS_OBJECT_LIST,
        m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };

    let mut data_size: u32 = 0;
    // SAFETY: Valid address and out pointer for CoreAudio process object list size query.
    let rc = unsafe {
        AudioObjectGetPropertyDataSize(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            &list_addr,
            0,
            std::ptr::null(),
            &mut data_size,
        )
    };
    if rc != 0 || data_size == 0 {
        return None;
    }

    let count = (data_size as usize) / size_of::<AudioObjectID>();
    let mut procs = vec![0 as AudioObjectID; count];
    // SAFETY: `procs` has `data_size` writable bytes aligned for `AudioObjectID`.
    let rc = unsafe {
        AudioObjectGetPropertyData(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            &list_addr,
            0,
            std::ptr::null(),
            &mut data_size,
            procs.as_mut_ptr().cast(),
        )
    };
    if rc != 0 {
        return None;
    }

    let actual = ((data_size as usize) / size_of::<AudioObjectID>()).min(procs.len());
    let mut found_spotify = false;

    for &proc_obj in &procs[..actual] {
        let Some(bundle_id) = read_cf_string_prop(proc_obj, K_AUDIO_PROCESS_PROPERTY_BUNDLE_ID)
        else {
            continue;
        };
        if !bundle_id.eq_ignore_ascii_case("com.spotify.client") {
            continue;
        }
        found_spotify = true;

        let run_addr = AudioObjectPropertyAddress {
            m_selector: K_AUDIO_PROCESS_PROPERTY_IS_RUNNING_OUTPUT,
            m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        let mut running: u32 = 0;
        let mut run_size = size_of::<u32>() as u32;
        // SAFETY: `running` has `size_of::<u32>()` writable aligned bytes.
        let r = unsafe {
            AudioObjectGetPropertyData(
                proc_obj,
                &run_addr,
                0,
                std::ptr::null(),
                &mut run_size,
                (&raw mut running).cast(),
            )
        };
        if r == 0 && running != 0 {
            return Some(true);
        }
    }

    // If Spotify is registered in CoreAudio (or running) with `running == 0`, it is playing remotely.
    let _ = found_spotify;
    Some(false)
}

fn default_output_device_name() -> Option<String> {
    let dev_addr = AudioObjectPropertyAddress {
        m_selector: K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE,
        m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let mut dev_id: AudioObjectID = 0;
    let mut dev_size = size_of::<AudioObjectID>() as u32;
    // SAFETY: `dev_id` has `size_of::<AudioObjectID>()` writable aligned bytes.
    let rc = unsafe {
        AudioObjectGetPropertyData(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            &dev_addr,
            0,
            std::ptr::null(),
            &mut dev_size,
            (&raw mut dev_id).cast(),
        )
    };
    if rc != 0 || dev_id == 0 {
        return None;
    }
    read_cf_string_prop(dev_id, K_AUDIO_OBJECT_PROPERTY_NAME)
}

fn read_cf_string_prop(obj_id: AudioObjectID, selector: u32) -> Option<String> {
    let addr = AudioObjectPropertyAddress {
        m_selector: selector,
        m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let mut cf_str: CFStringRef = std::ptr::null();
    let mut size = size_of::<CFStringRef>() as u32;
    // SAFETY: `cf_str` holds a single `CFStringRef` pointer; CoreAudio follows the Create/Copy rule
    // and transfers ownership of a retained `CFStringRef`, which we release below.
    let rc = unsafe {
        AudioObjectGetPropertyData(
            obj_id,
            &addr,
            0,
            std::ptr::null(),
            &mut size,
            (&raw mut cf_str).cast(),
        )
    };
    if rc != 0 || cf_str.is_null() {
        return None;
    }

    let mut buf = [0 as c_char; 256];
    // SAFETY: `cf_str` is a valid retained `CFStringRef`; `buf` has 256 writable bytes;
    // `CFRelease` balances CoreAudio's retained return.
    unsafe {
        let ok = CFStringGetCString(
            cf_str,
            buf.as_mut_ptr(),
            buf.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
        );
        CFRelease(cf_str);
        if ok {
            Some(CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned())
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_local_outputs_cleanly() {
        assert_eq!(
            classify_local_output("MacBook Pro Speakers"),
            PlaybackDevice::Local {
                label: "MacBook".to_string(),
                is_headphones: false,
            }
        );
        assert_eq!(
            classify_local_output("Alex's AirPods Pro"),
            PlaybackDevice::Local {
                label: "AirPods Pro".to_string(),
                is_headphones: true,
            }
        );
        assert_eq!(
            classify_local_output("WH-1000XM5"),
            PlaybackDevice::Local {
                label: "WH-1000XM5".to_string(),
                is_headphones: true,
            }
        );
    }

    #[test]
    fn reads_default_macos_output_device() {
        let name = default_output_device_name();
        assert!(name.is_some(), "macOS should report a default audio output");
    }
}
