# my-esp32

[English](README.md) | [繁體中文](README.zh-TW.md)

![TTGO T-Display 顯示台北天氣與 http://tdisplay.local/](assets/tdisplay-hero.jpg)

給 **LILYGO TTGO T-Display**（ESP32 + 1.14" ST7789）用的韌體。連上 Wi-Fi 後，在 LCD 顯示當地天氣，並在區網以 `http://tdisplay.local/` 提供同一份資料。

## 這個 repo 在做什麼

這是給 TTGO T-Display 用的 Rust `no_std` 韌體。開機後會：

1. 初始化 240×135 的 ST7789 螢幕與兩顆實體按鍵。
2. 掃描附近 Wi-Fi AP，並把結果畫在螢幕上。
3. 用 `wifi.env` 裡的帳密以 STA 模式連上網路。
4. 向 [Open-Meteo](https://open-meteo.com/) 抓目前天氣。
5. 用 mDNS 宣告 `tdisplay.local`，並在 80 埠跑一個區網 HTTP 伺服器。

螢幕有兩個頁面：

| 頁面 | 內容 |
| --- | --- |
| **Weather** | 溫度、天氣狀況、城市名稱、區網網址 |
| **Wi-Fi** | SSID、online / offline、區網網址 |

實體按鍵：

| 按鍵 | GPIO | 行為 |
| --- | --- | --- |
| 左鍵（BOOT） | GPIO0 | 切換頁面 |
| 右鍵 | GPIO35 | 切到天氣頁並立刻重抓 |

連線期間天氣約每 10 分鐘自動刷新。同一份資料會同步到區網網頁；網頁上 POST `/refresh` 等同按右鍵。

若尚未設定 `WIFI_SSID`（或仍是 `YOUR_SSID`），韌體會停在 **只掃描、不連線** 模式。

## 硬體

- 開發板：[LILYGO TTGO T-Display](https://www.lilygo.cc/products/lilygo%C2%AE-ttgo-t-display-1-14-inch-lcd-esp32-control-board)
- MCU：ESP32（Xtensa）
- 螢幕：ST7789，橫向 **240×135**
- 本韌體使用的 LCD 接腳：

| 訊號 | GPIO |
| --- | --- |
| MOSI | 19 |
| SCLK | 18 |
| CS | 5 |
| DC | 16 |
| RST | 23 |
| 背光 | 4 |

## 架構

```
src/
  main.rs      開機、LCD、Wi-Fi、頁面主迴圈
  weather.rs   Open-Meteo HTTP 客戶端與畫面繪製
  web.rs       區網 HTTP 伺服器（picoserve）
  mdns.rs      回應 <hostname>.local 的 mDNS A 記錄
  buttons.rs   GPIO0 / GPIO35 去抖與事件通道
build.rs       編譯時把 wifi.env 寫進韌體
```

執行環境是 Embassy（跑在 `esp-rtos` 上）。網路層是 `embassy-net` + `esp-radio`（STA）。Wi-Fi 韌體需要 heap，因此用 `esp-alloc` 配置記憶體。

## 技術棧

| 層級 | Crate / 工具 |
| --- | --- |
| 語言 | Rust 2024，`no_std` + `alloc` |
| Target | `xtensa-esp32-none-elf` |
| Toolchain | `rust-toolchain.toml` → `esp`（[esp-rs](https://github.com/esp-rs/esp-hal)） |
| HAL / 無線 | `esp-hal`、`esp-radio`、`esp-rtos`、`esp-alloc`、`esp-backtrace`、`esp-println` |
| 非同步 | Embassy（`embassy-executor`、`embassy-net`、`embassy-time`、`embassy-sync`、`embassy-futures`） |
| 顯示 | `mipidsi`（ST7789）+ `embedded-graphics` |
| HTTP 客戶端 | `reqwless` → Open-Meteo |
| HTTP 伺服器 | `picoserve`，埠 80 |
| 燒錄 / 監看 | `espflash flash --monitor`（見 `.cargo/config.toml`） |

`embassy-net` 啟用了 DHCPv4、靜態 IPv4、TCP、UDP、DNS，以及 mDNS 所需的 IPv4 multicast。

## 環境需求

1. [Rust](https://rustup.rs/) 與 **esp** toolchain（本 repo 已 pin）：

   ```bash
   rustup toolchain install esp
   ```

   第一次在 Xtensa 上開發可參考 [The Rust on ESP Book](https://docs.espressif.com/projects/rust/book/)。

2. [`espflash`](https://github.com/esp-rs/espflash)：

   ```bash
   cargo install espflash
   ```

3. 用 **可傳資料** 的 USB-C 線接 T-Display（只能充電的線不會出現序列埠）。

## 設定

複製範例檔後再改。`wifi.env` 已被 gitignore。

```bash
cp wifi.env.example wifi.env
```

| 變數 | 必填 | 預設 | 說明 |
| --- | --- | --- | --- |
| `WIFI_SSID` | 要連線才必填 | `YOUR_SSID` | AP 名稱 |
| `WIFI_PASSWORD` | WPA2 時必填 | `YOUR_PASSWORD` | 空字串代表開放網路 |
| `WEATHER_CITY` | 否 | `Taipei` | 顯示在螢幕 / 網頁上的地名 |
| `WEATHER_LAT` / `WEATHER_LON` | 否 | `25.05` / `121.53` | Open-Meteo 座標 |
| `WIFI_IP` | 否 | 空白 → DHCP | 靜態 IPv4 |
| `WIFI_GATEWAY` | 靜態 IP 時 | `x.x.x.1` | 閘道 |
| `WIFI_PREFIX` | 靜態 IP 時 | `24` | CIDR 前綴 |
| `WIFI_DNS` | 否 | 閘道 | DNS |
| `MDNS_HOSTNAME` | 否 | `tdisplay` | 回應 `{name}.local` |

同名環境變數會覆蓋 `wifi.env`。`build.rs` 在編譯期把值寫進 `OUT_DIR`，改 Wi-Fi 或城市後必須重新編譯。

## 編譯與燒錄

`.cargo/config.toml` 已把預設 target 設成 `xtensa-esp32-none-elf`，runner 設成 `espflash flash --monitor`。序列埠 log 等級為 `ESP_LOG=info`。

### 1. 接上開發板

1. 用 USB-C **資料線**接上 T-Display。
2. 確認電腦有出現序列埠：
   - macOS：`/dev/cu.usbserial-*`、`/dev/cu.wchusbserial*` 或 `/dev/cu.SLAB_USBtoUART`
   - Linux：`/dev/ttyUSB0` 或 `/dev/ttyACM0`
   - Windows：`COMx`
3. 沒有埠的話，依板子版本安裝 USB-UART 驅動（**CP210x** 或 **CH9102 / CH340**），並換一條線或另一個 USB 口。

列出 `espflash` 看得到的裝置：

```bash
espflash board-info
```

### 2. 燒機

在 repo 根目錄、填好 `wifi.env` 之後：

```bash
cargo run
```

這一步會編譯、寫入 flash、重設晶片，然後打開序列埠監看。保持這個視窗就能看到 Wi-Fi 掃描 / 連線 / 天氣 log。結束用 `Ctrl+C`。

常用變體：

```bash
cargo run --release          # 體積較小、較快的映像（opt-level = "s"、fat LTO）
cargo build --release        # 只編譯、不燒
espflash flash --monitor target/xtensa-esp32-none-elf/release/my-esp32
espflash flash --port /dev/cu.usbserial-XXXX --monitor
```

`esp-radio` 一律以 `opt-level = 3` 編譯。改 `wifi.env` 後一定要重新編譯，因為 `build.rs` 是在編譯期把設定寫進韌體的。

### 3. 下載模式（卡在 Connecting… 時）

不少 T-Display 能靠 DTR/RTS 自動進 ROM bootloader。若 `espflash` 停在 **Connecting…**，就手動進下載模式：

1. 按住**左鍵**（GPIO0 / BOOT）。
2. 按一下再放開 **RST**（板上那顆小 reset，不是右邊 GPIO35）。
3. 放開 GPIO0。
4. 再跑一次 `cargo run`（或 `espflash flash`）。

上傳時 USB 埠一直斷線，也用同一組步驟。

### 常見問題

| 狀況 | 處理 |
| --- | --- |
| 沒有序列埠 | 換資料線、換 USB 口、裝 CP210x / CH9102 驅動 |
| 卡在 Connecting… | 依上面 GPIO0 + RST 手動進下載模式 |
| Linux Permission denied | 把使用者加進 `dialout` / `uucp`，或裝 Espressif udev rules |
| 燒完螢幕全黑 | 等開機；背光是 GPIO4，正常會亮。映像沒寫完就再燒一次 |
| Wi-Fi / 城市不對 | 改 `wifi.env` 後再 `cargo run`，設定不會 OTA 更新 |

## 使用方式

1. 連線成功後，螢幕會顯示取得的 IP 與 `http://tdisplay.local/`。
2. 在**同一區網**的瀏覽器開啟該網址。若 mDNS 解不到（部分 Android 或訪客 Wi-Fi），改開 `http://<板子 IP>/`。
3. 網頁會顯示城市、溫度、天氣狀況，以及 **Refresh** 按鈕。
4. 左鍵在天氣 ↔ Wi-Fi 之間切換；右鍵（或網頁表單）會立刻重抓天氣。

mDNS 會在 `224.0.0.251:5353` 回應 `{MDNS_HOSTNAME}.local` 的 IPv4 A 記錄，並定期自我宣告。

## 授權

MIT OR Apache-2.0，見 `LICENSE-MIT` 與 `LICENSE-APACHE`。
