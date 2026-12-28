<p align="center">
  <b>English</b> ·
  <a href="docs/readme/README.ar.md">العربية</a>
</p>

<img alt="Rustychromix: the browser you already know, with a light shell written in Rust. Drawn as a Rustychromix window with one open tab and three sleeping ones" src="docs/readme/cover.png" width="100%">

<p align="center">
  <b>A Windows browser that puts idle tabs to sleep.</b><br>
  Tabs, bookmarks, incognito and shortcuts where you expect them, and ad blocking from the first start.<br>
  The browser is written in Rust. Pages are drawn by WebView2, the Chromium engine that comes with Windows.
</p>

<table align="center">
  <tr>
    <td align="center" width="25%"><h3>5 MB</h3>to download<br><sub>it uses the engine Windows already has</sub></td>
    <td align="center" width="25%"><h3>5 min</h3>until an idle tab sleeps<br><sub>you can change it</sub></td>
    <td align="center" width="25%"><h3>30 min</h3>until it leaves memory<br><sub>it reloads when you open it</sub></td>
    <td align="center" width="25%"><h3>0</h3>accounts and usage statistics<br><sub>your history stays on your PC</sub></td>
  </tr>
</table>

<p align="center">
  <a href="https://github.com/nourmamdouhdev/rustychromix/releases/latest"><img alt="Latest version" src="https://img.shields.io/github/v/release/nourmamdouhdev/rustychromix?label=download&labelColor=232326&color=ff6a1a"></a>
  <img alt="Windows 10 and 11, x64" src="https://img.shields.io/badge/Windows_10_%7C_11-x64-3d3d44?labelColor=232326">
  <img alt="Written in Rust" src="https://img.shields.io/badge/written_in-Rust-3d3d44?labelColor=232326">
  <img alt="Beta" src="https://img.shields.io/badge/status-beta-3d3d44?labelColor=232326">
</p>

<p align="center">
  <a href="https://github.com/nourmamdouhdev/rustychromix/releases/latest/download/RustychromixSetup.exe"><img alt="Download for Windows" src="https://img.shields.io/badge/Download_for_Windows-FF6A1A?style=for-the-badge&logo=windows11&logoColor=white"></a>
  <br>
  <a href="https://www.nourmamdouh.site"><img alt="Website of the author" src="https://img.shields.io/badge/nourmamdouh.site-232326?style=flat-square&logo=googlechrome&logoColor=white"></a>
</p>

> [!WARNING]
> **Windows may say "Windows protected your PC" when you open the installer.** It is not code-signed yet, so Windows does not know
> the publisher. Click **More info**, then **Run anyway**. The notes of every release list the installer's SHA-256, so you can check
> that you have the same file.

> [!IMPORTANT]
> **Get Rustychromix only from this repository's [Releases](https://github.com/nourmamdouhdev/rustychromix/releases).** The browser
> tells you when there is a new version and opens that page. It never installs anything by itself.

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Gives memory back</b><br>
      Tabs you are not using are frozen, and later removed from memory.
      Tabs that play sound are left alone.
    </td>
    <td width="33%" valign="top">
      <b>Blocks ads and trackers</b><br>
      Shields uses Brave's open-source ad-blocking engine with EasyList, EasyPrivacy and uBlock Origin's
      filters. One click turns it off for a site.
    </td>
    <td width="33%" valign="top">
      <b>Feels familiar</b><br>
      The tabs, menu, address bar and shortcuts you know from Chrome and Brave, in light or dark,
      following Windows.
    </td>
  </tr>
</table>

<img alt="Rustychromix with three tabs open, showing the Wikipedia article about web browsers" src="docs/readme/browse.png" width="100%">

## Memory

Eight sites open, 75 seconds after start:

| Browser | Private memory | Commit |
|---|--:|--:|
| **Rustychromix** | **554 MB** | **816 MB** |
| Brave | 683 MB | 986 MB |
| Chrome | 847 MB | 1,116 MB |
| Rustychromix, background tabs asleep | 216 MB | 527 MB |
| Rustychromix, background tabs unloaded | 184 MB | 257 MB |

This is a small test on one PC, not a promise. We have not measured speed against other browsers.

<details>
<summary><b>How it was measured, and where it falls short</b></summary>

- Sites: Wikipedia, BBC, GitHub, Reddit, Stack Overflow, The Guardian, YouTube and rust-lang.org. December 2026, all three browsers
  on Chromium 159, with profiles that had been used before.
- "Private memory" is the private working set of all the browser's processes; "commit" is the memory they have reserved.
- The first three rows are the second of two rounds. In the first round, commit was 836 MB for Rustychromix, 1,103 MB for Brave and
  1,407 MB for Chrome. Its private figure for Rustychromix (213 MB) is left out, because it did not fit the commit figure.
- The sleeping and unloaded rows are one run each. Brave and Chrome can put tabs to sleep too; that was not measured.
- The build measured was a little older than the first release.
- Pages decide most of it. In an earlier test with a news site that plays several videos, Rustychromix used more memory than Brave.

</details>

## What it does

- **Tabs.** Drag to reorder, reopen closed ones, and find the tabs of your last session when you start again.
- **Shields.** Blocks ads and trackers, shows how many on each page, and can be turned off per site.
- **Incognito.** A separate window that does not save history, cookies or open tabs.
- **Address bar.** Suggestions from your history; anything that is not an address is searched on Google.
- **The rest.** Bookmarks and a bookmarks bar, history, downloads, printing, zoom, full screen, developer tools, a pop-up blocker
  and clearing browsing data.
- **Crashes.** A crashed page reloads, and a crash of the whole engine brings your tabs back.
- **Windows.** Can be your default browser.

<details>
<summary><b>More detail</b></summary>

**Restored tabs.** Only the active tab loads at start. The others load when you open them, so a long session does not slow the start.

**Sleeping tabs.** A tab in the background is frozen after 5 minutes and removed from memory after 30. An unloaded tab reloads when
you open it; it loses its back and forward history and anything typed into the page. Both times can be changed in the
[settings](#under-the-hood).

**Incognito.** Bookmarks you add and files you download there are kept. Websites, your employer or school and your internet provider
may still see what you do.

**Filter lists.** They are downloaded at the first start and refreshed after 4 days.

</details>

<table>
  <tr>
    <td width="50%"><img alt="The menu, with new tab, incognito, history, downloads, zoom, print and developer tools" src="docs/readme/menu.png" width="100%"><br><sub>The menu</sub></td>
    <td width="50%"><img alt="The incognito start page, listing what is not saved and who may still see your activity" src="docs/readme/incognito.png" width="100%"><br><sub>Incognito</sub></td>
  </tr>
</table>

<img alt="Shields open on a page, with the number of blocked ads and trackers and a button to turn it off for the site" src="docs/readme/shields.png" width="100%">

<sub>Shields, from the button at the end of the address bar.</sub>

## Install

[Download RustychromixSetup.exe](https://github.com/nourmamdouhdev/rustychromix/releases/latest/download/RustychromixSetup.exe) and
open it. You need 64-bit Windows 11, or Windows 10 version 1809 or later. No administrator password is needed. The installer speaks English and Arabic,
and adds Microsoft's WebView2 if your PC does not have it.

<details>
<summary><b>Default browser, updating, uninstalling</b></summary>

**Default browser:** open the menu and choose **Set as default browser…**. Windows then lets you pick Rustychromix.

**Updating:** when there is a new version, the menu shows **Update available**. Download the new installer and run it over the old
version; your tabs, bookmarks and history stay.

**Uninstalling:** from Windows Settings › Apps. The uninstaller asks whether to delete your browsing data too.

</details>

<details>
<summary><b>Build from source</b></summary>

You need [Rust](https://rustup.rs) and a MinGW-w64 toolchain on `PATH`, for example [WinLibs](https://winlibs.com). Visual Studio is
not needed.

```powershell
git clone https://github.com/nourmamdouhdev/rustychromix
cd rustychromix
$env:CARGO_TARGET_DIR = 'target'   # the repository's default is a folder on drive D:
cargo test
cargo run --release
```

To run it somewhere else, copy `rustychromix.exe` together with `WebView2Loader.dll`.

**Making a release:** raise `version` in `Cargo.toml`, commit, then push a tag with the same number, such as `v0.9.1`.
[GitHub Actions](.github/workflows/release.yml) tests, builds and publishes the installer. `release.ps1` does the same build on your
own PC; it also needs Node.js and [Inno Setup 6](https://jrsoftware.org/isinfo.php).

</details>

**Found a bug or have an idea?** Open an [issue](https://github.com/nourmamdouhdev/rustychromix/issues).

## Under the hood

<details>
<summary><b>Keyboard</b></summary>

| Keys | Action |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | New tab, close tab, reopen closed tab |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Tab</kbd> | Next tab, previous tab |
| <kbd>Ctrl</kbd>+<kbd>1</kbd> … <kbd>9</kbd> | Go to a tab |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> | Incognito window |
| <kbd>Ctrl</kbd>+<kbd>L</kbd>, <kbd>Alt</kbd>+<kbd>D</kbd> or <kbd>F6</kbd> | Address bar |
| <kbd>Alt</kbd>+<kbd>←</kbd> / <kbd>Alt</kbd>+<kbd>→</kbd> / <kbd>Alt</kbd>+<kbd>Home</kbd> | Back, forward, home |
| <kbd>Ctrl</kbd>+<kbd>R</kbd> or <kbd>F5</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd> | Reload, reload without the cache |
| <kbd>Ctrl</kbd>+<kbd>D</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>B</kbd> | Bookmark this tab, show the bookmarks bar |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> / <kbd>Ctrl</kbd>+<kbd>J</kbd> | History, downloads |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> | Print |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Del</kbd> | Clear browsing data |
| <kbd>F11</kbd> / <kbd>F12</kbd> | Full screen, developer tools |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>W</kbd> | Close the browser |

</details>

<details>
<summary><b>Settings and data</b></summary>

Your profile is in the first of these that applies:

1. the folder named in the `RUSTYCHROMIX_DATA` environment variable
2. a folder named `User Data` next to `rustychromix.exe`
3. `%LOCALAPPDATA%\Rustychromix`

Close the browser, then edit `settings.json` in that folder:

| Setting | Default | Meaning |
|---|--:|---|
| `restore_tabs` | `true` | Bring back the last session's tabs at start |
| `suspend_after_minutes` | `5` | Freeze a background tab after this long |
| `unload_after_minutes` | `30` | Remove a background tab from memory after this long |

`log.txt` in the same folder notes starts, exits and crashes. It never contains addresses, and incognito windows do not write to it.

</details>

<details>
<summary><b>Privacy</b></summary>

There is no account, no advertising and no usage statistics, and we never receive your history. These connections are made without
you opening a page:

- **Filter lists** for Shields, from easylist.to, ublockorigin.github.io and raw.githubusercontent.com.
- **Updates:** about once a day, the browser asks GitHub for the latest version number.
- **WebView2** is Microsoft's. Its SmartScreen protection may send addresses and information about downloads to Microsoft, and it may
  send diagnostic data according to your Windows settings. See the [Microsoft Privacy Statement](https://privacy.microsoft.com/privacystatement).

</details>

<details>
<summary><b>Project layout</b></summary>

| File | What it holds |
|---|---|
| `src/main.rs` | The window, tabs, commands and memory policy |
| `src/view.rs` | WebView2: creating pages and turning their callbacks into events |
| `src/ui.html` | The tab strip, address bar and menus |
| `src/shields.rs` | Ad blocking and the filter lists |
| `src/store.rs`, `src/nav.rs`, `src/pages.rs` | Saved data, addresses, and the built-in pages |
| `src/update.rs`, `src/win.rs` | The update check, and Windows itself |
| `installer/`, `release.ps1` | The installer and the release build |

</details>

<details>
<summary><b>How it is made</b></summary>

Rustychromix is written with AI coding tools, directed by one developer who decides what gets built and how it should behave.
Unit tests run before every release is published.

Rust runs the browser itself: the window, tabs, ad blocking and memory policy. It does not make web pages lighter. They are drawn by
Chromium, as in Chrome and Brave, which is also why sites look the same. The memory savings come from a small shell, blocked ads and
sleeping tabs.

</details>

## Status

Rustychromix is a beta, and so far it has been tested on one Windows 11 PC. Not there yet:

- extensions and syncing
- several normal windows at once; starting it again returns to the open one
- search suggestions from Google
- updates that install themselves

Bug reports are welcome, above all from Windows 10 and from PCs with several displays.

## Thanks

[adblock-rust](https://github.com/brave/adblock-rust) by Brave is the engine behind Shields. The filters come from
[EasyList](https://easylist.to) and [uBlock Origin](https://github.com/gorhill/uBlock), with uBlock's scriptlets as published by
[Ghostery](https://github.com/ghostery); the lists have their own licenses.

Built with [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), [windows-rs](https://github.com/microsoft/windows-rs),
[webview2-rs](https://github.com/wravery/webview2-rs), [winit](https://github.com/rust-windowing/winit),
[Inno Setup](https://jrsoftware.org/isinfo.php) and many more. The installed `THIRD-PARTY-LICENSES.txt` lists their licenses. The layout
of this page follows [rustyfiles](https://github.com/gelenmedya/rustyfiles).

Rustychromix is not affiliated with Google, Brave or Microsoft.
