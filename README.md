# my-esp32

[English](README.md) | [繁體中文](README.zh-TW.md)

![TTGO T-Display showing Taipei weather at http://tdisplay.local/](assets/tdisplay-hero.jpg)

Firmware for a **LILYGO TTGO T-Display** (ESP32 + 1.14" ST7789). It joins Wi-Fi, shows local weather on the LCD, and serves the same data on the LAN at `http://tdisplay.local/`.

## What this repo does

This is a `no_std` Rust firmware for the TTGO T-Display. After boot it:

1. Initializes the 240×135 ST7789 LCD and the two board buttons.
2. Scans nearby Wi-Fi access points and prints them on the screen.
3. Connects as a station (STA) using credentials from `wifi.env`.
4. Fetches current weather from [Open-Meteo](https://open-meteo.com/).
5. Advertises `tdisplay.local` over mDNS and runs an HTTP server on port 80.

The LCD has two pages:

| Page | Contents |
| --- | --- |
| **Weather** | Temperature, condition, city, and the LAN URL |
| **Wi-Fi** | SSID, online/offline status, and the LAN URL |

Physical buttons:

| Button | GPIO | Action |
| --- | --- | --- |
| Left (BOOT) | GPIO0 | Switch page |
| Right | GPIO35 | Jump to Weather and fetch now |

Weather also refreshes every 10 minutes while the board is online. The same snapshot is published to the LAN website; posting `/refresh` from the page is equivalent to pressing the right button.

If `WIFI_SSID` is unset (or still `YOUR_SSID`), the firmware stays in **scan-only** mode: it lists APs and never joins a network.

## Hardware

- Board: [LILYGO TTGO T-Display](https://www.lilygo.cc/products/lilygo%C2%AE-ttgo-t-display-1-14-inch-lcd-esp32-control-board)
- MCU: ESP32 (Xtensa)
- Display: ST7789, landscape **240×135**
- LCD wiring used by this firmware:

| Signal | GPIO |
| --- | --- |
| MOSI | 19 |
| SCLK | 18 |
| CS | 5 |
| DC | 16 |
| RST | 23 |
| Backlight | 4 |

## Architecture

```
src/
  main.rs      boot, LCD, Wi-Fi, page loop
  weather.rs   Open-Meteo HTTP client + LCD drawing
  web.rs       LAN HTTP server (picoserve)
  mdns.rs      mDNS A-record responder for <hostname>.local
  buttons.rs   debounce + event channel for GPIO0 / GPIO35
build.rs       bakes wifi.env into the binary at compile time
```

Runtime is Embassy on `esp-rtos`. Networking is `embassy-net` over `esp-radio` (STA). Heap is allocated with `esp-alloc` because the Wi-Fi stack needs it.

## Tech stack

| Layer | Crate / tool |
| --- | --- |
| Language | Rust 2024, `no_std` + `alloc` |
| Target | `xtensa-esp32-none-elf` |
| Toolchain | `rust-toolchain.toml` → channel `esp` ([esp-rs](https://github.com/esp-rs/esp-hal)) |
| HAL / radio | `esp-hal`, `esp-radio`, `esp-rtos`, `esp-alloc`, `esp-backtrace`, `esp-println` |
| Async | Embassy (`embassy-executor`, `embassy-net`, `embassy-time`, `embassy-sync`, `embassy-futures`) |
| Display | `mipidsi` (ST7789) + `embedded-graphics` |
| HTTP client | `reqwless` → Open-Meteo |
| HTTP server | `picoserve` on port 80 |
| Flash / monitor | `espflash flash --monitor` (see `.cargo/config.toml`) |

`embassy-net` is built with DHCPv4, static IPv4, TCP, UDP, DNS, and IPv4 multicast (needed for mDNS).

## Prerequisites

1. [Rust](https://rustup.rs/) with the **esp** toolchain (the repo pins it):

   ```bash
   rustup toolchain install esp
   ```

   See [The Rust on ESP Book](https://docs.espressif.com/projects/rust/book/) if this is a first-time Xtensa setup.

2. [`espflash`](https://github.com/esp-rs/espflash):

   ```bash
   cargo install espflash
   ```

3. A **data** USB-C cable (charge-only cables will not show a serial port).

## Configure

Copy the example env file and edit it. `wifi.env` is gitignored.

```bash
cp wifi.env.example wifi.env
```

| Variable | Required | Default | Meaning |
| --- | --- | --- | --- |
| `WIFI_SSID` | yes (to join) | `YOUR_SSID` | Access point name |
| `WIFI_PASSWORD` | if the AP is WPA2 | `YOUR_PASSWORD` | Empty string = open network |
| `WEATHER_CITY` | no | `Taipei` | Label shown on LCD / web |
| `WEATHER_LAT` / `WEATHER_LON` | no | `25.05` / `121.53` | Open-Meteo coordinates |
| `WIFI_IP` | no | empty → DHCP | Static IPv4 |
| `WIFI_GATEWAY` | with static IP | `x.x.x.1` | Gateway |
| `WIFI_PREFIX` | with static IP | `24` | CIDR prefix |
| `WIFI_DNS` | no | gateway | DNS server |
| `MDNS_HOSTNAME` | no | `tdisplay` | Answers `{name}.local` |

The same keys can be passed as environment variables; they override `wifi.env`. `build.rs` writes the values into `OUT_DIR` at compile time, so changing Wi-Fi or city requires a rebuild.

## Build and flash

`.cargo/config.toml` sets the default target to `xtensa-esp32-none-elf` and the runner to `espflash flash --monitor`. Serial logs use `ESP_LOG=info`.

### 1. Plug in the board

1. Connect the T-Display with a USB-C **data** cable.
2. Confirm a serial port appeared:
   - macOS: `/dev/cu.usbserial-*`, `/dev/cu.wchusbserial*`, or `/dev/cu.SLAB_USBtoUART`
   - Linux: `/dev/ttyUSB0` or `/dev/ttyACM0`
   - Windows: `COMx`
3. If nothing shows up, install the USB-UART driver for that revision (**CP210x** or **CH9102 / CH340**) and try another cable or USB port.

List ports that `espflash` can see:

```bash
espflash board-info
```

### 2. Flash

From the repo root, after `wifi.env` is filled in:

```bash
cargo run
```

That compiles, writes the image, resets the chip, and opens the serial monitor. Leave it running to watch Wi-Fi scan / connect / weather logs. Stop with `Ctrl+C`.

Useful variants:

```bash
cargo run --release          # smaller / faster image (opt-level = "s", fat LTO)
cargo build --release        # compile only
espflash flash --monitor target/xtensa-esp32-none-elf/release/my-esp32
espflash flash --port /dev/cu.usbserial-XXXX --monitor
```

`esp-radio` is always compiled with `opt-level = 3`. Changing `wifi.env` requires a rebuild because `build.rs` bakes those values in at compile time.

### 3. Download mode (if it hangs on “Connecting…”)

Many T-Display boards auto-reset into the ROM bootloader via DTR/RTS. If `espflash` sits on **Connecting…**, put it in download mode by hand:

1. Hold the **left** button (GPIO0 / BOOT).
2. Press and release **RST** (the small reset button on the board, not the right GPIO35 key).
3. Release GPIO0.
4. Run `cargo run` (or `espflash flash`) again.

Same sequence if the USB port keeps dropping during upload.

### Troubleshooting

| Symptom | What to try |
| --- | --- |
| No serial port | Data cable, another USB port, CP210x / CH9102 driver |
| Hangs at Connecting… | Manual GPIO0 + RST sequence above |
| Permission denied (Linux) | Add your user to `dialout` / `uucp`, or install Espressif udev rules |
| LCD stays black after flash | Wait for boot; backlight is GPIO4 and should come on. Re-flash if the image did not finish writing |
| Wrong Wi-Fi / city | Edit `wifi.env`, then `cargo run` again — credentials are not updated over the air |

## Using it

1. After a successful join, the LCD shows the assigned IP and `http://tdisplay.local/`.
2. Open that URL from a browser on the **same LAN**. If mDNS does not resolve (some Android / guest Wi-Fi setups), use `http://<board-ip>/` instead.
3. The page shows city, temperature, and condition, plus a **Refresh** button.
4. Left button toggles Weather ↔ Wi-Fi. Right button (or the web form) fetches weather immediately.

mDNS answers IPv4 A records for `{MDNS_HOSTNAME}.local` on `224.0.0.251:5353`, and periodically announces itself.

## License

MIT OR Apache-2.0. See `LICENSE-MIT` and `LICENSE-APACHE`.
