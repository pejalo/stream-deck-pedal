#!/bin/bash

# Build the release binary
echo "Building release binary..."
cargo build --release

# Create app bundle structure
APP_NAME="Stream Deck Pedal.app"
CONTENTS_DIR="${APP_NAME}/Contents"
MACOS_DIR="${CONTENTS_DIR}/MacOS"
RESOURCES_DIR="${CONTENTS_DIR}/Resources"

echo "Creating app bundle structure..."
mkdir -p "${MACOS_DIR}"
mkdir -p "${RESOURCES_DIR}"

# Copy binary
cp target/release/stream-deck-pedal "${MACOS_DIR}/"

# Create Info.plist
cat > "${CONTENTS_DIR}/Info.plist" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>stream-deck-pedal</string>
    <key>CFBundleIdentifier</key>
    <string>com.example.stream-deck-pedal</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Stream Deck Pedal</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>1.0.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>LSUIElement</key>
    <true/>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
</dict>
</plist>
EOF

# Copy ICNS icon to app bundle for Finder/Dock/Accessibility display
cp "resources/icon.icns" "${RESOURCES_DIR}/AppIcon.icns"
echo "Copied resources/icon.icns to app bundle"

# Copy PNG icon for menu bar tray icon
cp "resources/menu.png" "${RESOURCES_DIR}/menu.png"
echo "Copied resources/menu.png for menu bar icon"

# Ad-hoc sign the binary (required for Apple Silicon)
codesign --force --deep --sign - "${APP_NAME}"

echo ""
echo "Build complete: ${APP_NAME}"
echo ""
echo "To install:"
echo "  1. Copy ${APP_NAME} to /Applications/"
echo "  2. Add /Applications/${APP_NAME} to System Settings > Privacy & Security > Accessibility"
echo "  3. Launch the app from Launchpad or Finder (not Terminal)"
echo ""
echo "Icon source: resources/icon.png"
