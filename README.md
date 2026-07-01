# Stream Deck Pedal Bridge

A lightweight, native macOS application that converts Elgato Stream Deck Pedal presses into mouse clicks and keyboard events. It runs entirely in the background via a menu bar icon, without requiring the official Elgato software.

This was built by AI. Use at your own risk. Save some tokens and customize it with your own AI to your liking.

## Features

* **Left Pedal**: Hold Right Command key (useful for dictation in apps like MacWhisper)
* **Middle Pedal**: Hold Left Mouse Button (for click and drag operations)
* **Right Pedal**: Hold Right Mouse Button (for click and drag operations)
* **Native macOS Experience**: Runs as a faceless background application with a menu bar icon
* **Low Latency**: Direct USB HID communication
* **No Bloat**: Bypasses the official Elgato software entirely

## Requirements

* **macOS** (Apple Silicon or Intel)
* **Rust toolchain** (for building from source)
* **libusb** (required for HID communication)
  ```bash
  brew install libusb
  ```
* **Stream Deck Pedal** connected via USB
* **Important**: The official Elgato Stream Deck software must **not** be running, as it holds an exclusive lock on the USB device

## Building from Source

1. Clone the repository
2. Build the release binary:
   ```bash
   cargo build --release
   ```
   The compiled binary will be located at `target/release/stream-deck-pedal`

## Usage

### Discovery Mode (Recommended First Step)

Different hardware revisions of the pedal may use different USB report layouts. It's strongly recommended to verify your pedal's button mapping before first use:

```bash
cargo run --release -- --discover
```

Press each pedal (left, middle, right) and observe which bytes change from `00` to `01`. The default mapping assumes:
- **Byte 4**: Left pedal
- **Byte 5**: Middle pedal
- **Byte 6**: Right pedal

If your pedal shows different byte positions, edit `src/main.rs` and update the `PEDAL_LEFT_IDX`, `PEDAL_MIDDLE_IDX`, and `PEDAL_RIGHT_IDX` constants to match your hardware.

### Running the Application

To run directly via Cargo:
```bash
cargo run --release
```

To run the compiled binary:
```bash
./target/release/stream-deck-pedal
```

### Installing System-Wide

Via Cargo:
```bash
cargo install --path .
```

Or manually:
```bash
cp target/release/stream-deck-pedal /usr/local/bin/
```

### Building a Native macOS App

For a native `.app` bundle with menu bar integration:

```bash
chmod +x build_macos_app.sh
./build_macos_app.sh
cp -r "Stream Deck Pedal.app" /Applications/
```

Then add `/Applications/Stream Deck Pedal.app` to **System Settings > Privacy & Security > Accessibility**

## Troubleshooting

### Pedal Not Detected

**Verify hardware detection:**
```bash
system_profiler SPUSBDataType | grep -A 10 "Stream Deck"
```
If you see no output, try a different USB port or cable. The pedal must appear in System Information for this software to work.

**Check USB Vendor/Product IDs:**
If the pedal appears in system_profiler but the app still fails, verify the IDs match the constants in `src/main.rs`:
- Vendor ID: `0x0fd9`
- Product ID: `0x0086`

Different hardware revisions may use different IDs. Update `src/main.rs` if yours differ.

**Ensure the official Elgato software is not running:**
Check Activity Monitor for "Stream Deck" processes and quit them.

**Try running with sudo:**
```bash
sudo ./target/release/stream-deck-pedal
```
First verify the pedal appears in system_profiler without sudo.

### Pedal Connects But Buttons Don't Work

**1. Run discovery mode to verify button mapping:**
```bash
cargo run --release -- --discover
```
Watch which bytes change when pressing pedals. Standard layout: byte 4 = Left, byte 5 = Middle, byte 6 = Right.

If your pedal uses different bytes, edit `src/main.rs` and update:
```rust
const PEDAL_LEFT_IDX: usize = 4;
const PEDAL_MIDDLE_IDX: usize = 5;
const PEDAL_RIGHT_IDX: usize = 6;
```

**2. Grant Accessibility permission (required for input simulation):**

Open **System Settings > Privacy & Security > Accessibility**

Click the **+** button and add your terminal application:
- `/System/Applications/Utilities/Terminal.app`

Or if using iTerm2/VS Code, add that application instead.

> **Important**: You must fully quit (⌘Q) and restart your terminal after granting permission for it to take effect.

> **Note**: The application will not generate permission prompts automatically. You must manually add your terminal to Accessibility.

**3. Check for errors:**
The debug output will show "ERROR:" messages if input simulation fails, usually indicating missing Accessibility permissions.

### Error: "No HID devices with requested VID/PID found"

The pedal is not communicating with macOS. Common causes:
* Faulty USB cable (try another)
* Insufficient power (try a direct port, not a hub)
* Device needs reset (unplug, wait 10 seconds, replug)

## Contributing

Contributions are welcome! Please feel free to submit a Pull Request.

## License

This project is open source. See the repository for license details.

## Acknowledgments

* Built with [hidapi](https://github.com/libusb/hidapi) for USB HID communication
* Uses [tao](https://github.com/tauri-apps/tao) and [tray-icon](https://github.com/tauri-apps/tray-icon) for the menu bar integration
* Paw Icon by Linearicons on [Icon-Icons.com](https://icon-icons.com/authors/210-linearicons)
