#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="Cue.app"
DIST_DIR="$ROOT_DIR/dist"
APP_DIR="$DIST_DIR/$APP_NAME"
CONTENTS_DIR="$APP_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"

echo "Building release binary..."
cargo build --release --manifest-path "$ROOT_DIR/Cargo.toml"

rm -rf "$APP_DIR"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR" "$ROOT_DIR/assets"

cp "$ROOT_DIR/target/release/cue" "$MACOS_DIR/cue"
chmod +x "$MACOS_DIR/cue"

# Generate crisp vector macOS AppIcon.icns & assets/icon.png matching the in-app Cue logo.
ICON_TMP="$(mktemp -d)"
trap 'rm -rf "$ICON_TMP"' EXIT
ICONSET_DIR="$ICON_TMP/AppIcon.iconset"
mkdir -p "$ICONSET_DIR"

if command -v swift >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
    swift - "$ICON_TMP/icon_1024.png" <<'SWIFT'
import AppKit

let outPath = CommandLine.arguments[1]
let size: CGFloat = 1024
let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil,
    pixelsWide: Int(size),
    pixelsHigh: Int(size),
    bitsPerSample: 8,
    samplesPerPixel: 4,
    hasAlpha: true,
    isPlanar: false,
    colorSpaceName: .calibratedRGB,
    bytesPerRow: 0,
    bitsPerPixel: 0
)!

NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)

let margin: CGFloat = 88
let box = NSRect(x: margin, y: margin, width: size - margin * 2, height: size - margin * 2)
let radius = box.width * 0.225
let squircle = NSBezierPath(roundedRect: box, xRadius: radius, yRadius: radius)

let top = NSColor(srgbRed: 0.14, green: 0.17, blue: 0.16, alpha: 1.0)
let bot = NSColor(srgbRed: 0.07, green: 0.09, blue: 0.08, alpha: 1.0)
NSGradient(starting: top, ending: bot)?.draw(in: squircle, angle: 270)

NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.18).setStroke()
squircle.lineWidth = 6
squircle.stroke()

let barW = box.width * 0.125
let barR = barW * 0.5
let gap = box.width * 0.095
let totalW = barW * 3 + gap * 2
let startX = box.minX + (box.width - totalW) * 0.5

let specs: [(CGFloat, NSColor)] = [
    (0.32, NSColor(srgbRed: 0.11, green: 0.78, blue: 0.38, alpha: 0.92)),
    (0.54, NSColor(srgbRed: 0.30, green: 0.92, blue: 0.56, alpha: 1.0)),
    (0.38, NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.88)),
]

for (idx, item) in specs.enumerated() {
    let bh = box.height * item.0
    let bx = startX + CGFloat(idx) * (barW + gap)
    let by = box.minY + (box.height - bh) * 0.5
    item.1.setFill()
    NSBezierPath(roundedRect: NSRect(x: bx, y: by, width: barW, height: bh), xRadius: barR, yRadius: barR).fill()
}

NSGraphicsContext.restoreGraphicsState()

let png = rep.representation(using: .png, properties: [:])!
try png.write(to: URL(fileURLWithPath: outPath))
SWIFT

    sips -z 512 512 "$ICON_TMP/icon_1024.png" --out "$ROOT_DIR/assets/icon.png" >/dev/null
    for sz in 16 32 128 256 512; do
        sips -z "$sz" "$sz" "$ICON_TMP/icon_1024.png" --out "$ICONSET_DIR/icon_${sz}x${sz}.png" >/dev/null
        sz2=$((sz * 2))
        sips -z "$sz2" "$sz2" "$ICON_TMP/icon_1024.png" --out "$ICONSET_DIR/icon_${sz}x${sz}@2x.png" >/dev/null
    done
    iconutil -c icns "$ICONSET_DIR" -o "$RESOURCES_DIR/AppIcon.icns"
fi

cat > "$CONTENTS_DIR/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>cue</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>com.jacobpwills.cue</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Cue</string>
    <key>CFBundleDisplayName</key>
    <string>Cue</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>LSUIElement</key>
    <true/>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSAppleEventsUsageDescription</key>
    <string>Cue reads the currently playing Spotify track and sends playback controls.</string>
</dict>
</plist>
PLIST

if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep --sign - "$APP_DIR" >/dev/null 2>&1 || true
fi

echo "Created $APP_DIR"

if [[ "${1:-}" == "--install" ]]; then
    rm -rf "/Applications/$APP_NAME"
    cp -R "$APP_DIR" "/Applications/$APP_NAME"
    echo "Installed to /Applications/$APP_NAME"
fi
