use hidapi::HidApi;
use std::io::IsTerminal;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::thread;
use std::time::Duration;
use core_graphics::event::{CGEvent, CGEventTap, CGEventType, CGMouseButton, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use std::sync::mpsc::{channel, Receiver};

// Menu bar imports
use tao::event_loop::{ControlFlow, EventLoopBuilder};
#[cfg(target_os = "macos")]
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::{
    TrayIconBuilder, 
    menu::{Menu, MenuItem}, 
    menu::MenuEvent
};

// Elgato Stream Deck Pedal USB identifiers
const VENDOR_ID: u16 = 0x0fd9;
const PRODUCT_ID: u16 = 0x0086;
const REPORT_SIZE: usize = 64;

static MIDDLE_PEDAL_PRESSED: AtomicBool = AtomicBool::new(false);

// HID report byte indices for pedal states (0 = released, 1 = pressed)
// These values are hardware-specific. Run with --discover to verify your pedal's mapping.
// Common layout: Left=byte4, Middle=byte5, Right=byte6
const PEDAL_LEFT_IDX: usize = 4;   // Left foot pedal -> Right Command key (MacWhisper dictation)
const PEDAL_MIDDLE_IDX: usize = 5; // Middle foot pedal -> Left mouse button (hold for drag)
const PEDAL_RIGHT_IDX: usize = 6;  // Right foot pedal -> Right mouse button (hold for drag)

// Keycode for Right Command key (kVK_RightCommand = 0x36)
const KEY_RIGHT_COMMAND: u16 = 0x36;

/// Shows an alert box using AppleScript. Used when running as an app without terminal.
fn show_alert(title: &str, message: &str) {
    let escaped_title = title.replace("\"", "\\\"");
    let escaped_msg = message.replace("\"", "\\\"");
    let script = format!(
        r#"display alert "{}" message "{}" buttons {{"OK"}} default button 1 as critical"#,
        escaped_title,
        escaped_msg
    );
    let _ = std::process::Command::new("osascript")
        .args(&["-e", &script])
        .output();
}

/// Handles fatal errors by printing to stderr and showing an alert if not in terminal.
fn fatal_error(message: &str) -> ! {
    eprintln!("FATAL ERROR: {}", message);
    if !std::io::stderr().is_terminal() {
        show_alert("Stream Deck Pedal Error", message);
    }
    std::process::exit(1);
}

/// Posts a keyboard event using CoreGraphics directly.
fn send_key_event(keycode: u16, down: bool) -> Result<(), String> {
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| "Failed to create CGEventSource".to_string())?;
    
    let event = CGEvent::new_keyboard_event(source, keycode, down)
        .map_err(|_| "Failed to create keyboard CGEvent".to_string())?;
    
    event.post(CGEventTapLocation::HID);
    Ok(())
}

/// Posts a mouse button event using CoreGraphics directly.
/// This ensures the event is posted to the HID event tap with the current
/// cursor location, which is required for click-and-drag to work properly
/// with physical mouse movements on macOS.
fn send_mouse_event(button: CGMouseButton, down: bool) -> Result<(), String> {
    // Create an event source using the HID system state so that
    // synthetic mouse button events are injected at the hardware level.
    // This allows the window server to properly track drag operations
    // when holding a pedal and moving the physical mouse.
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| "Failed to create CGEventSource".to_string())?;

    // Get the current mouse location by creating a dummy event
    let loc_source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| "Failed to create location source".to_string())?;
    let dummy_event = CGEvent::new(loc_source)
        .map_err(|_| "Failed to create dummy CGEvent".to_string())?;
    let location = dummy_event.location();

    // Determine the correct event type
    let event_type = match (button, down) {
        (CGMouseButton::Left, true) => CGEventType::LeftMouseDown,
        (CGMouseButton::Left, false) => CGEventType::LeftMouseUp,
        (CGMouseButton::Right, true) => CGEventType::RightMouseDown,
        (CGMouseButton::Right, false) => CGEventType::RightMouseUp,
        _ => return Err("Unsupported mouse button".to_string()),
    };

    // Create the mouse event with the current cursor location
    let event = CGEvent::new_mouse_event(
        source,
        event_type,
        location,
        button,
    ).map_err(|_| "Failed to create mouse CGEvent".to_string())?;

    // Post to the HID event tap so it integrates with physical mouse movements
    event.post(CGEventTapLocation::HID);
    
    Ok(())
}

fn event_tap_thread() {
    // Create the event tap
    let tap = match CGEventTap::new(
        CGEventTapLocation::HID,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::Default,
        vec![CGEventType::MouseMoved],
        |_proxy, event_type, event: &CGEvent| -> Option<CGEvent> {
            // Check if middle pedal is pressed
            if MIDDLE_PEDAL_PRESSED.load(Ordering::SeqCst) {
                // If it's a mouse moved event, convert it to a left mouse dragged event
                if matches!(event_type, CGEventType::MouseMoved) {
                    // Get the current mouse location
                    let location = event.location();
                    // Create a new left mouse dragged event
                    let source = match CGEventSource::new(CGEventSourceStateID::HIDSystemState) {
                        Ok(src) => src,
                        Err(_) => return Some(event.clone()),
                    };
                    let dragged_event = match CGEvent::new_mouse_event(
                        source,
                        CGEventType::LeftMouseDragged,
                        location,
                        CGMouseButton::Left,
                    ) {
                        Ok(evt) => evt,
                        Err(_) => return Some(event.clone()),
                    };
                    // Post the dragged event
                    dragged_event.post(CGEventTapLocation::HID);
                    // Return None to suppress the original mouse moved event
                    return None;
                }
            }
            // Otherwise, pass through the event
            Some(event.clone())
        },
    ) {
        Ok(t) => t,
        Err(e) => {
            let msg = format!("Failed to create event tap: {:?}. Make sure Accessibility permissions are granted.", e);
            fatal_error(&msg);
        }
    };
    
    // Create a run loop source and add the tap to it
    let run_loop_source = tap.mach_port.create_runloop_source(0).unwrap();
    let run_loop = core_foundation::runloop::CFRunLoop::get_current();
    unsafe {
        run_loop.add_source(&run_loop_source, core_foundation::runloop::kCFRunLoopCommonModes);
    }
    
    // Enable the tap
    tap.enable();
    
    // Run the run loop
    core_foundation::runloop::CFRunLoop::run_current();
}

fn run_pedal_loop(shutdown_rx: Receiver<()>, discover_mode: bool) {
    // Start the event tap thread only if not in discovery mode
    if !discover_mode {
        thread::spawn(event_tap_thread);
    }
    
    let api = match HidApi::new() {
        Ok(api) => api,
        Err(e) => {
            fatal_error(&format!("Failed to initialize HID API: {}. Is libusb installed?", e));
        }
    };
    
    let device = match api.open(VENDOR_ID, PRODUCT_ID) {
        Ok(dev) => dev,
        Err(e) => {
            fatal_error(&format!(
                "Could not open Stream Deck Pedal: {}\n\
                 Ensure:\n\
                 1. The pedal is plugged in via USB\n\
                 2. The official Elgato software is NOT running (quit from Activity Monitor)\n\
                 3. Another instance of this app is not running already
                 4. You have USB permissions",
                e
            ));
        }
    };
    
    // Set non-blocking mode so we can check for shutdown signal
    device.set_blocking_mode(false).ok();
    
    // Track previous state of each pedal (0 = released, 1 = pressed)
    let mut last_left: u8 = 0;
    let mut last_middle: u8 = 0;
    let mut last_right: u8 = 0;

    // For discover mode: track previous buffer to detect changes
    let mut prev_buf = [0u8; REPORT_SIZE];
    let mut first_packet = true;

    println!("Stream Deck Pedal connected!");
    
    if discover_mode {
        println!("DISCOVERY MODE: Press each pedal to see which byte changes.");
        println!("Will show one line when pressed, one line when released.");
        println!("Standard mapping: byte 4 = Left, byte 5 = Middle, byte 6 = Right\n");
    } else {
        println!("Bridge mode active.");
        println!("  Left Pedal: Hold Right Command key (for MacWhisper dictation)");
        println!("  Middle Pedal: Hold Left mouse button (for click and drag)");
        println!("  Right Pedal: Hold Right mouse button (for click and drag)");
        println!("");
        println!("IMPORTANT: If clicking/typing doesn't work, grant Accessibility permission:");
        println!("  System Settings > Privacy & Security > Accessibility");
        println!("Add your terminal app (Terminal/iTerm2/VS Code) and restart this program.");
        println!("");
        println!("Press Ctrl+C to exit.\n");
    }

    loop {
        // Check for shutdown signal (non-blocking)
        if shutdown_rx.try_recv().is_ok() {
            println!("Shutting down...");
            break;
        }
        
        let mut buf = [0u8; REPORT_SIZE];
        
        match device.read_timeout(&mut buf, 100) {
            Ok(len) if len > 0 => {
                if discover_mode {
                    // Show hex dump on first packet or when something interesting happens
                    if first_packet {
                        let hex: Vec<String> = buf[..std::cmp::min(len, 8)].iter()
                            .map(|b: &u8| format!("{:02x}", b))
                            .collect();
                        println!("First packet ({} bytes): {}", len, hex.join(" "));
                        println!("Waiting for pedal presses...\n");
                        first_packet = false;
                    }
                    
                    // Compare with previous buffer to detect changes
                    for i in 0..len {
                        let prev = prev_buf[i];
                        let curr = buf[i];
                        
                        if prev != curr {
                            // Determine what changed
                            if prev == 0x00 && curr == 0x01 {
                                // Pedal pressed
                                let pedal_name = match i {
                                    PEDAL_LEFT_IDX => "Left",
                                    PEDAL_MIDDLE_IDX => "Middle",
                                    PEDAL_RIGHT_IDX => "Right",
                                    _ => "Unknown"
                                };
                                
                                let mapping_status = match i {
                                    PEDAL_LEFT_IDX | PEDAL_MIDDLE_IDX | PEDAL_RIGHT_IDX => 
                                        format!("✓ Mapped correctly to PEDAL_{}_IDX", pedal_name.to_uppercase()),
                                    _ => 
                                        format!("✗ Unknown byte index (update constants in code)")
                                };
                                
                                println!("PRESSED: {} pedal (byte[{}] = 0x{:02x}) {}", 
                                    pedal_name, i, curr, mapping_status);
                            } else if prev == 0x01 && curr == 0x00 {
                                // Pedal released
                                let pedal_name = match i {
                                    PEDAL_LEFT_IDX => "Left",
                                    PEDAL_MIDDLE_IDX => "Middle",
                                    PEDAL_RIGHT_IDX => "Right",
                                    _ => "Unknown"
                                };
                                
                                println!("RELEASED: {} pedal (byte[{}] = 0x{:02x})", 
                                    pedal_name, i, curr);
                            } else {
                                // Unexpected value change (not 0<->1)
                                println!("UNEXPECTED: byte[{}] changed from 0x{:02x} to 0x{:02x} (expected 0x00 <-> 0x01)",
                                    i, prev, curr);
                            }
                        }
                    }
                    
                    // Update previous buffer
                    prev_buf[..len].copy_from_slice(&buf[..len]);
                    
                    continue;
                }

                let left = buf.get(PEDAL_LEFT_IDX).copied().unwrap_or(0);
                let middle = buf.get(PEDAL_MIDDLE_IDX).copied().unwrap_or(0);
                let right = buf.get(PEDAL_RIGHT_IDX).copied().unwrap_or(0);
                
                // Left Pedal: Right Command Key (hold while pressed, release when lifted)
                if left != last_left {
                    if left == 0x01 {
                        println!("DEBUG: Left pedal pressed -> Right Command press");
                        if let Err(e) = send_key_event(KEY_RIGHT_COMMAND, true) {
                            eprintln!("ERROR: Failed to press Right Command key: {} (Check Accessibility permissions)", e);
                        }
                    } else {
                        println!("DEBUG: Left pedal released -> Right Command release");
                        if let Err(e) = send_key_event(KEY_RIGHT_COMMAND, false) {
                            eprintln!("ERROR: Failed to release Right Command key: {} (Check Accessibility permissions)", e);
                        }
                    }
                    last_left = left;
                }
                
                // Middle Pedal: Left Mouse Button (hold while pressed, release when lifted)
                if middle != last_middle {
                    if middle == 0x01 {
                        println!("DEBUG: Middle pedal pressed -> Left mouse down");
                        MIDDLE_PEDAL_PRESSED.store(true, Ordering::SeqCst);
                        if let Err(e) = send_mouse_event(CGMouseButton::Left, true) {
                            eprintln!("ERROR: Failed to press left mouse button: {} (Check Accessibility permissions)", e);
                        }
                    } else {
                        println!("DEBUG: Middle pedal released -> Left mouse up");
                        MIDDLE_PEDAL_PRESSED.store(false, Ordering::SeqCst);
                        if let Err(e) = send_mouse_event(CGMouseButton::Left, false) {
                            eprintln!("ERROR: Failed to release left mouse button: {} (Check Accessibility permissions)", e);
                        }
                    }
                    last_middle = middle;
                }
                
                // Right Pedal: Right Mouse Button (hold while pressed, release when lifted)
                if right != last_right {
                    if right == 0x01 {
                        println!("DEBUG: Right pedal pressed -> Right mouse down");
                        if let Err(e) = send_mouse_event(CGMouseButton::Right, true) {
                            eprintln!("ERROR: Failed to press right mouse button: {} (Check Accessibility permissions)", e);
                        }
                    } else {
                        println!("DEBUG: Right pedal released -> Right mouse up");
                        if let Err(e) = send_mouse_event(CGMouseButton::Right, false) {
                            eprintln!("ERROR: Failed to release right mouse button: {} (Check Accessibility permissions)", e);
                        }
                    }
                    last_right = right;
                }
            }
            Ok(_) => {} // Empty read
            Err(e) => {
                // hidapi returns -1 for timeout in non-blocking mode, don't spam errors
                if e.to_string().contains("timeout") || e.to_string().contains("-1") {
                    // Normal timeout, just continue
                } else {
                    eprintln!("USB read error (will retry): {}", e);
                    sleep(Duration::from_secs(1));
                }
            }
        }
        
        // Small sleep to prevent high CPU usage (10ms = 100Hz polling)
        sleep(Duration::from_millis(10));
    }
}

fn load_icon() -> tray_icon::Icon {
    let exe_path = std::env::current_exe().expect("Failed to get executable path");
    
    // Try app bundle location first (production): 
    // Stream Deck Pedal.app/Contents/Resources/menu.png
    let app_bundle_icon = exe_path
        .parent()
        .and_then(|p1| p1.parent())
        .map(|p2| p2.join("Resources/menu.png"));
    
    // Try development location (running from target/release/ or target/debug/):
    // Go up to project root and look in resources/
    let dev_icon = exe_path
        .parent()
        .and_then(|p1| p1.parent())
        .and_then(|p2| p2.parent())
        .map(|p3| p3.join("resources/menu.png"));
    
    let icon_path = app_bundle_icon.filter(|p| p.exists())
        .or_else(|| dev_icon.filter(|p| p.exists()))
        .expect("menu.png not found in Resources/ or resources/");
    
    let image = image::open(&icon_path)
        .unwrap_or_else(|_| panic!("Failed to open icon at {:?}", icon_path));
    
    // Resize to 44x44 for menu bar (Retina compatible)
    let image = image.resize(44, 44, image::imageops::FilterType::Lanczos3);
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    
    tray_icon::Icon::from_rgba(rgba.into_raw(), width, height)
        .expect("Failed to create icon")
}

fn main() {
    let args: Vec<std::string::String> = std::env::args().collect();
    let discover_mode = args.iter().any(|a| a == "--discover");
    
    // If running in discover mode from terminal, don't show menu bar
    // Note: We also check if stderr is a terminal to determine if we should show alerts vs console output
    if discover_mode {
        let (_tx, rx) = channel::<()>();
        run_pedal_loop(rx, true);
        return;
    }
    
    // GUI mode with menu bar
    let (shutdown_tx, shutdown_rx) = channel::<()>();
    
    // Spawn pedal handling in background thread - wrap in Option so we can take() it later
    let _pedal_handle = thread::spawn(move || {
        run_pedal_loop(shutdown_rx, false);
    });
    
    let mut event_loop = EventLoopBuilder::new().build();
    
    // Set up menu bar and hide from Dock - MUST be done before event_loop.run()
    #[cfg(target_os = "macos")]
    event_loop.set_activation_policy(ActivationPolicy::Accessory);
    
    let menu = Menu::new();
    let quit_item = MenuItem::new("Quit", true, None);
    let _ = menu.append(&quit_item);
    
    let menu_channel = MenuEvent::receiver();
    
    let icon = load_icon();
    
    let _tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Stream Deck Pedal")
        .with_icon(icon)
        .with_icon_as_template(true)
        .build()
        .expect("Failed to create tray icon");
    
    event_loop.run(move |_event, _, control_flow| {
        *control_flow = ControlFlow::Poll;
        
        // Check for menu events (50 times per second is plenty for a menu)
        if let Ok(event) = menu_channel.try_recv() {
            if event.id == quit_item.id() {
                println!("Quit requested, signaling shutdown...");
                // Signal shutdown to pedal thread
                let _ = shutdown_tx.send(());
                // Don't block waiting for the thread - just exit
                // The pedal thread will exit on its next iteration
                *control_flow = ControlFlow::Exit;
                return;
            }
        }
        
        std::thread::sleep(Duration::from_millis(20));
    });
}
