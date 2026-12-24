# nasa-wallpaper
![GitHub Release](https://img.shields.io/github/v/release/davidpob99/nasa-wallpaper)
![Crates.io Version](https://img.shields.io/crates/v/nasa-wallpaper)
![AUR Version](https://img.shields.io/aur/version/nasa-wallpaper)
![GitHub Downloads](https://img.shields.io/github/downloads/davidpob99/nasa-wallpaper/total)
![License](https://img.shields.io/github/license/davidpob99/nasa-wallpaper)

A lightweight tool to automatically set your desktop wallpaper with stunning NASA images.
You can choose images from:

* [APOD (Astronomical Picture of the Day)](https://science.nasa.gov/apod/)
* [NASA Image Library](https://images.nasa.gov/)

![Example](https://images-assets.nasa.gov/image/iss040e008244/iss040e008244~small.jpg)

---

## 🌍 Supported Platforms

* **Windows**
* **macOS**
* **GNOME**, **KDE**, **Cinnamon**, **Unity**, **Budgie**, **XFCE**, **LXDE**, **MATE**, **Deepin**
* **i3**

---

## ⚡ Installation

* **Windows (PowerShell):**

  ```powershell
  irm https://github.com/solarisin/nasa-wallpaper/releases/latest/download/install.ps1 | iex
  ```

  Uninstall:

  ```powershell
  & ([scriptblock]::Create((irm https://github.com/solarisin/nasa-wallpaper/releases/latest/download/install.ps1))) -Uninstall
  ```

* **Linux & macOS (`curl | sh`):**

  ```sh
  curl -fsSL https://github.com/solarisin/nasa-wallpaper/releases/latest/download/install.sh | sh
  ```

  Uninstall:

  ```sh
  curl -fsSL https://github.com/solarisin/nasa-wallpaper/releases/latest/download/install.sh | sh -s -- --uninstall
  ```

* **Crates:** `cargo install nasa-wallpaper`
* **Manual:** download the executable for your OS and architecture from the [Releases](https://github.com/solarisin/nasa-wallpaper/releases) page.
* **Arch Linux:** install directly from the [AUR](https://aur.archlinux.org/packages/nasa-wallpaper/).

---

## 🔧 Build from Source

Requirements: [Rust](https://www.rust-lang.org/) **2021 edition or newer**.

Clone the repository and run:

```bash
cargo build --release
```

The compiled binary will be available under `target/release/`.

---

## 🚀 Quick Usage

* Set today’s APOD as wallpaper:

  ```bash
  nasa-wallpaper apod
  ```

* Set the APOD for **March 27, 1999**:

  ```bash
  nasa-wallpaper apod -d 1999-03-27
  ```

* Show APOD information without changing the wallpaper:

  ```bash
  nasa-wallpaper apod --info
  ```

* Download a lower-resolution version of the APOD (max 1280 px):

  ```bash
  nasa-wallpaper apod --low --date 2014-09-18
  ```

* Choose a wallpaper display mode (place `--mode` before the subcommand):

  ```bash
  nasa-wallpaper --mode fit apod
  ```

  Modes: `center`, `crop` (default), `fit`, `span`, `stretch`, and `tile`.
  The mode also applies to `nasa_image`.

* Set a random image from the NASA Image Library:

  ```bash
  nasa-wallpaper nasa_image
  ```

* Set a random image with the keyword *earth*:

  ```bash
  nasa-wallpaper nasa_image -q earth
  ```

* Use the `-a` and `-n` shortcuts from earlier versions in place of `apod` and `nasa_image`:

  ```bash
  nasa-wallpaper -a -d 1999-03-27
  nasa-wallpaper -n -q earth
  ```

* Show help:

  ```bash
  nasa-wallpaper help
  ```

### ⏰ Automatic Scheduling (Windows & Linux)

You can schedule `nasa-wallpaper` to refresh your desktop background automatically without administrator/root privileges:

* **Daily refresh** at 09:00 local time (default):

  ```bash
  nasa-wallpaper schedule install --daily 09:00 -- apod
  ```

* **Recurring interval** with custom options (and optional logon/login trigger):

  ```bash
  nasa-wallpaper schedule install --every 1h --on-logon -- --mode fit nasa_image -q nebula
  ```

* **Inspect status** or **remove** the schedule:

  ```bash
  nasa-wallpaper schedule status
  nasa-wallpaper schedule uninstall
  ```

**Platform notes:**
* **Windows:** Registers a per-user Task Scheduler job (`\nasa-wallpaper\Refresh`) running headlessly without flashing a console window, catching up missed runs after sleep and running on battery power. Run output is logged to `%LOCALAPPDATA%\nasa-wallpaper\schedule.log`.
* **Linux:** Installs user-level `systemd --user` units (`nasa-wallpaper.service` and `nasa-wallpaper.timer`) under `${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/`. On non-systemd systems, `schedule install` prints an equivalent `crontab` line. For minimal window managers started via `startx` (such as `i3`), ensure your `.xinitrc` runs `systemctl --user import-environment DISPLAY XAUTHORITY` so `systemd --user` inherits your display session.

### ℹ️ APOD notes

On **September 29, 2026**, NASA moved APOD from `apod.nasa.gov` to [science.nasa.gov/apod](https://science.nasa.gov/apod/) and the old `api.nasa.gov` APOD API stopped working. nasa-wallpaper now uses NASA Science's [APOD API](https://science.nasa.gov/wp-json/wp/v2/apod-basic/140918), which brings a few changes:

* **No API key needed.** The `--key` / `-k` option has been removed, so drop it from any existing commands or scripts.
* **Today's APOD** is based on the current date in US Eastern time. If today's picture hasn't been published yet, a warning is shown and the wallpaper is left unchanged.
* **Videos** are not set as wallpaper; their information and a link to the APOD page are shown instead.
* **`--low`** only works for images hosted on `assets.science.nasa.gov`. For other images it shows a warning rather than downloading the full-size version.

📖 **Full documentation:** [Wiki – Command Line Help](https://github.com/davidpob99/nasa-wallpaper/wiki/Command%E2%80%90Line-Help)

---

## 🤝 Contributing

Contributions are welcome! 🎉

If you’d like to contribute:

1. Fork this repository
2. Create a issue (patch or feature)
3. Create a local branch that corresponds to the issue. To easily identify the purpose of branches different keywords must be used:
   - Patch branches must be named `patch-[issue number]-[short description]`
   - Feature branches must be named `feature-[issue number]-[short description]`
4. Commit your changes
5. Push the branch
6. Open a Pull Request. Please ensure that an issue exists before submitting your contribution as a pull request

---

## 📜 License

This project is licensed under the [APACHE 2.0 License](LICENSE).
