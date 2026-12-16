# Azure Boost

A small, light companion app for Windows 11, made by **frz**.

Azure Boost frees RAM in one safe click and explains RAM, CPU, GPU, temperature and game FPS in plain words. A little azure helper called **Azu** keeps it friendly. It is built in Rust with `egui`/`eframe`: no Electron, no WebView, no browser engine.

- Dark, simple interface.
- No installer. No account. No internet. No telemetry.
- Target: under 50 MB RAM when idle (this is a design target; it was not measured on a real Windows PC yet).
- "Made by frz" is in the sidebar footer and on the Settings & About page.

---

## Run it on Windows 11

### Option A: use the built exe

`dist/AzureBoost.exe` is a 64-bit Windows build made from this source tree.

1. Copy `dist/AzureBoost.exe` to a folder you like.
2. Double-click it. No installer and no admin rights are needed for Clean and the gauges.
3. For temperature only: right-click the exe and choose **Run as administrator**.

The exe is not code-signed, so Windows SmartScreen may show a warning. Choose **More info -> Run anyway** only if you trust where the file came from. You can also build it yourself with Option B.

### Option B: build from source

1. Install Rust from <https://rustup.rs> (stable toolchain, 64-bit).
2. Install **Visual Studio Build Tools 2022** with the **Desktop development with C++** workload. This gives Rust the linker it needs on Windows.
3. Open a terminal in this folder and run:

   ```powershell
   cargo run --release
   ```

   To get a standalone exe:

   ```powershell
   cargo build --release
   ```

4. Run `target\release\azure-boost.exe`.

The first build takes a few minutes. Later builds are fast. No extra runtime or DLL is needed.

---

## What each part really does

### 1. One-click Clean

1. Press **Clean** on the Boost page.
2. Azure Boost reads the running processes, picks only apps from its fixed safe list, groups them by app, and shows the list with RAM use for each app and a total.
3. Nothing closes yet. Press **Close N apps** to continue, or **Keep them open** to cancel.
4. For each approved app, the safety checks run again on a fresh process list. Then the app is closed without admin rights.
5. Azure Boost waits about 350 ms, reads available physical RAM again, and shows the result:
   - how many background processes closed and which apps they were;
   - **RAM freed** = the increase in available physical RAM, rounded to the nearest MB;
   - the RAM those apps used before closing, as a second number.

If Windows does not report more free RAM right away (other apps may be allocating at the same moment), the app says so instead of pretending. It then shows the total working set of the apps that closed.

No admin rights are needed for normal user apps. If Windows refuses to close an app, it is listed under **Skipped** with a reason, and the rest of the clean continues.

#### What Clean may close

Only processes whose executable name is on this fixed list, outside the Windows folder:

- **Chat, music and sync apps:** Spotify, Discord, Slack, Microsoft Teams (new and classic), Telegram, WhatsApp, Skype, OneDrive, Dropbox.
- **Game launchers:** Steam, Epic Games Launcher, EA app, Origin, Ubisoft Connect, Battle.net, GOG Galaxy, Riot Client.
- **Launcher helpers:** Spotify Web Helper, Steam Web Helper, Epic Web Helper.
- **Startup extras:** Wallpaper Engine (32-bit and 64-bit), Java updater, Google updater, Edge updater, iTunes Helper, Adobe Collab Sync, Adobe Creative Cloud helper, Adobe IPC Broker, Adobe Acrobat helper.

The full machine-readable list is `ALLOW_LIST` in `src/cleaner.rs`.

#### What Clean never closes

- Windows system processes, security software, drivers, audio, network and the desktop shell. They are not on the safe list.
- Explorer / shell processes.
- Azure Boost itself.
- The app or game in the foreground window, all of its parent processes up to and including its launcher, and its child processes.
- A process with no readable image path, or an image path inside the Windows directory (for example `C:\Windows\System32`).
- Unknown processes. If it is not on the safe list, Clean ignores it.
- Browsers, Office apps, Zoom and other unknown programs are left alone, even if they use RAM.

#### Extra safety checks

- The executable name in the process list must match the executable name of the image path.
- The selection is repeated against a fresh snapshot for each app that is closed.
- The low-level close function checks the safe list and Windows directory again before it calls `TerminateProcess`.
- If the desktop shell (Explorer) is in front, it is not treated as a game, so normal apps are still candidates.
- If a user app is already closed when its turn comes, it is quietly left out.
- If a process is now in front, it is skipped with "you are using it".

#### Known limits of Clean

- It closes only the processes it knows. Helper processes that are not on the list stay open.
- It does not stop services, scheduled tasks, drivers or startup entries.
- Closing OneDrive or Dropbox pauses sync. Closing a game launcher is skipped while a game launched by it is in front.
- Windows Store/MSIX versions of apps may be protected by Windows; they will show as skipped if they cannot be closed.

### 2. Live gauges

All gauges update about once per second in a background thread, so the window stays responsive.

| Gauge | Source | Notes |
| --- | --- | --- |
| RAM | `GlobalMemoryStatusEx` | Shows used / total in GB and percent. |
| CPU | `GetSystemTimes` deltas | Percent across all cores. |
| GPU | Windows PDH performance counter `\GPU Engine(*)\Utilization Percentage` | Adds up instances of the same engine type, then shows the busiest engine type. If the counter is missing, the card shows "No GPU counter" instead of a wrong value. |
| Temperature | Optional WMI read | Needs admin rights. See below. |
| FPS estimate | Foreground app's GPU share + screen refresh rate | See the FPS section below. |

#### Temperature

- Without admin rights, the card says **Needs admin** in a calm way. Nothing crashes and no subprocess is started.
- When Azure Boost runs as administrator, a hidden PowerShell helper runs every 10 seconds. It first tries **LibreHardwareMonitor**'s WMI provider (`root/LibreHardwareMonitor`, `Sensor`, `SensorType='Temperature'`, CPU/Package/Core sensors). If that is not available, it tries the Windows WMI thermal zone (`root/WMI`, `MSAcpi_ThermalZoneTemperature`).
- Values outside 0..125 °C are ignored.
- If no sensor answers, the card says **Not available**. Many laptops do not expose a temperature sensor through WMI. Azure Boost does not install LibreHardwareMonitor. If LibreHardwareMonitor is already running as admin with its WMI provider enabled, Azure Boost can use it.
- The optional temperature helper is the only PowerShell use in the app. It is not started without admin rights, and each check has a 12-second timeout. The helper exits after each reading. While it runs (as admin only), Task Manager may briefly show extra memory for PowerShell; without admin it never starts, which keeps normal use lighter.

### 3. FPS counter (an estimate, not a frame count)

The FPS page shows a big number with an **ESTIMATE - NOT MEASURED** label. This is honest: Azure Boost does not count real frames and does not ship or run PresentMon.

How the estimate is made:

1. Windows PDH reports GPU engine use per process, for example `pid_4242_..._engtype_3D`.
2. For the app in front, Azure Boost adds up its instances per engine type and takes the busiest engine type. That is the foreground GPU share (0–100%).
3. Estimate = round(screen refresh rate in Hz × foreground GPU share / 100).
   For example: 30% GPU share on a 60 Hz screen gives an estimate of 18 FPS. 100% gives 60 FPS.
4. The result is capped between 1 and the screen refresh rate. Below 0.5% GPU share there is no estimate, and the page shows `--`.

The screen refresh rate comes from the current primary display mode (`EnumDisplaySettingsW`); it falls back to 60 Hz.

Because of the formula, the number is a rough activity signal. It is not accurate frame rate: a light game that runs at 60 FPS with only 30% GPU use may show about 18. Treat it as an estimate.

When you switch away from your game to Azure Boost, the last non-shell foreground app and its last GPU share are kept for up to 10 seconds, so you can read the value. The page says **Last in front** when the value is cached and **In front now** when it is live. Explorer and Azure Boost itself do not count as the game.

For true FPS, use a frame capture tool such as **PresentMon**, or the game's own counter.

### 4. Azu, the companion

- Azu is a small azure face drawn with egui shapes. Its mood is calm, cheerful or worried.
- The speech bubble reacts to RAM and temperature. After a clean it says what happened.
- Short tips about RAM, FPS, heat and startup apps rotate every 14 seconds. **Another tip** shows the next one.
- If temperature needs admin, Azu mentions it calmly, and a reminder appears every fourth tip.
- Tips can be turned off in Settings. Messages are short and do not pop up over other windows.

---

## Project layout

| File | Purpose |
| --- | --- |
| `src/main.rs` | Starts the native eframe window. |
| `src/app.rs` | Dark UI: Boost, Gauges, FPS, Settings & About. |
| `src/cleaner.rs` | Safe list, protection rules, preview grouping, clean report, most tests. |
| `src/model.rs` | Shared data types, RAM/refresh helpers, FPS estimate formula. |
| `src/gpu.rs` | Pure parsing and summarising of Windows GPU Engine counter instances. |
| `src/temperature.rs` | Optional WMI temperature output parser and PowerShell script. |
| `src/companion.rs` | Azu's moods, tips and drawn face. |
| `src/platform/windows.rs` | Real Windows calls (RAM, CPU, GPU, processes, temperature worker). |
| `src/platform/fallback.rs` | Small non-Windows fallback for development: real RAM/CPU from `/proc`, no Clean, no GPU, no temperature. |
| `src/platform/mod.rs` | One-second metrics thread. |

---

## Checks

Run these in the project folder:

```bash
cargo check
cargo check --target x86_64-pc-windows-gnu
cargo test
```

At the time of writing:

- `cargo check` passes on Linux with no warnings.
- `cargo check --target x86_64-pc-windows-gnu` passes with no warnings, so the Windows-specific code compiles for Windows.
- `cargo test` passes 33 unit tests on Linux. They cover the safe list, protection of the foreground app and its launcher, Windows-path checks, preview grouping, report wording, GPU instance parsing and summing, temperature output parsing, the FPS estimate bounds, and Azu's moods and tips.

`cargo check` does not link or run a Windows exe. See the next section.

---

## What was not tested

This project was built in a headless Linux environment. There was no Windows 11 PC, no display and no audio/GPU hardware here.

Not tested on real hardware:

- Closing real processes on Windows and the real "RAM freed" numbers.
- The Windows GPU Engine PDH counter values, including multi-adapter and multi-engine setups.
- Temperature reading through LibreHardwareMonitor or Windows WMI, with and without admin.
- The foreground-game protection on real games and launchers.
- The built exe on Windows: startup, clean run, text rendering, window layout and DPI scaling. The UI was not viewed here; only the pure logic was tested.
- Idle RAM under 50 MB. This is a target, not a measured result.
- Windows SmartScreen or antivirus behavior for the unsigned exe.

The GPU, temperature and Clean code is compiled for Windows, but the platform calls themselves were not exercised.

### What frz should check on his laptop

1. Start `AzureBoost.exe` and look at the Boost page. Does the layout fit the screen?
2. Open Task Manager and compare RAM, CPU and GPU with the Gauges page.
3. Press Clean with a few safe apps open (for example Discord and Spotify). Check the preview, close them, and compare "RAM freed" with Task Manager.
4. Start a game and check the FPS page: it should say **In front now** while the game is focused and switch to **Last in front** when Azure Boost is focused. Treat the number as an estimate only.
5. Check the temperature card as a normal user ("Needs admin") and, if he wants, with **Run as administrator**.
6. Check Azure Boost's own memory use in Task Manager when idle.
7. If right-click -> Properties -> Details shows no publisher, that is expected; the exe is not signed.

---

## Made by frz

Azure Boost is made by **frz**, with Azu keeping an eye on things. That credit appears in the sidebar footer and on the Settings & About page.
