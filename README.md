# Clippit

**A local-first clipboard manager, launcher and AI assistant for GNOME.** Everything runs on your
computer: clipboard history, a Raycast-style launcher, a spell checker for any text field, a reply
assistant and an AI chat that can actually use your system. By default nothing leaves your machine —
only when you ask for a web search or turn on a provider under **AI Providers**.

🇧🇷 [Leia em português](README.pt-BR.md)

## What it does

| | Default shortcut |
|---|---|
| **Launcher** — apps (found by what they do, in Portuguese or English, even with a typo), Settings panels, app actions, folders and files, websites, math and unit conversions, system controls, window tiling, emoji, snippets | `Alt+Space` |
| **Clipboard history** — text, links, code, colors, files and images, with the app each copy came from; screenshots are OCR'd so you can search the text inside them; search by meaning; pin, transform, paste (as plain text or with formatting) | `Alt+C` |
| **Paste queue** — collect several copies, then paste them in order | `Alt+Q` collects, `Alt+N` pastes |
| **Your documents** *(opt-in)* — ask about the folders you choose; the local model answers with the passages it used | — |
| **Background agents** — close the launcher and the AI keeps working; a notification tells you when it is done or needs you, and **O que a IA fez** shows (and undoes) what it did | `Shift+Esc` stops |
| **Copy rules** — skip, trim, clean tracking links, replace or pin what you copy, per app or type | — |
| **External agents** *(opt-in)* — an MCP server so Claude Code, Codex or Cursor can search your history and documents (read-only) | — |
| **Global dictation** *(opt-in)* — speak in any app: the text is pasted into the focused field, or **Ditar para a IA** sends it to the chat | `Ctrl+Alt+V` records / stops |
| **Read text from the screen** *(opt-in)* — drag a rectangle and the text in it is read locally (OCR) and copied | `Ctrl+Alt+R` |
| **Screenshot tool** — the screen freezes, you drag an area and mark it up (pen, arrow, box, highlighter, text, numbered steps, mosaic), then copy or save it; the AI can read its text, hide emails, phone and ID numbers and keys, answer questions about it or translate it. It never uploads or shares anything by itself | `Alt+P` |
| **Developer toolbox** — JSON, Base64, URL, hashes, UUID, timestamps, JWT decode and case conversions, right in the launcher | `>` in the launcher |
| **Browser bookmarks and history** *(opt-in)* — matching bookmarks (and history) from Firefox and Chromium-based browsers in the launcher search | — |
| **History vault** — API keys and passwords in an encrypted file, out of the history; moving a clip there erases every text copy (screenshots that show it are left alone); it locks itself when idle, on screen lock and on suspend | command **Cofre** (`atalho_cofre` optional) |
| **AI chat** — a local LLM with 38 tools: web search, open apps, move windows, volume/brightness, read and organize files, convert PDFs and images, git status, background build tasks, notes, reminders… | `Alt+I` |
| **Text actions** — summarize, translate, explain or rewrite the selected text | `Alt+A` |
| **Spell checker** — a badge next to any text field; one key fixes everything | `Alt+O` / `Alt+S` |
| **Reply assistant** — reads the conversation in the focused window (WhatsApp, Slack…) and suggests replies | `Alt+K` |
| **Game mode** — moves the AI off the GPU; games are detected automatically | `Ctrl+Shift+E` |
| **Doctor** — checks every part of Clippit every 2 minutes and fixes what breaks | — |

Every shortcut can be changed in **Settings → Shortcuts**, and the AI models in **Settings → Artificial
intelligence**. **Settings → Launcher → Feature guide** explains each feature.

> The settings app is available in English and Brazilian Portuguese (**Settings → General → Language**); the
> rest of the interface is in Brazilian Portuguese for now. Translations are welcome.

## Requirements

- **GNOME Shell 46–50 on Wayland.** 46 is the one used day to day (a real session on Zorin OS 18, based on
  Ubuntu 24.04). 47, 48, 49 and 50 (Fedora 41–44) are verified **only** by a headless smoke test in CI: an isolated
  GNOME Shell with software rendering and fake tools that drives the launcher, the top bar menu, a background AI
  turn, dictation, region OCR and the vault screen. Nobody has used them in a real session yet. `metadata.json`
  lists exactly the versions that pass that test, so on anything newer you may need
  `disable-extension-version-validation`, or use **Hyprland / Sway / niri** with the Quickshell interface (see
  below).
- Debian/Ubuntu packages (the installer lists the missing ones).
- [Rust](https://rustup.rs) to build.
- For the AI: about 4 GB of disk. A GPU with Vulkan (NVIDIA, AMD or Intel) makes it fast; it also runs on
  the CPU with the small model.

### macOS native preview

An experimental SwiftUI/AppKit app is available in [`apps/macos`](apps/macos/README.md)
(macOS 14+, Swift 6, Apple Silicon development target). It includes clipboard history, an app/file
launcher, text chat/actions through the shared Python providers, and local Vision OCR/region capture.
GNOME/Quickshell are not required. AI needs installed Python 3.9+ and a configured API or running local
server. This is not full Linux parity: dictation, vault, contextual automation and managed models are
still pending. Build instructions, privacy limits and remaining real-session checks are documented
there. The installer below is for Linux.

## Install

```bash
git clone https://github.com/kaiolabs/Clippit.git
cd Clippit
./scripts/install.sh --deps
```

The installer builds everything, installs it for your user only (`~/.local`), starts the services,
sets up the shortcuts and offers to download the AI engine ([llama.cpp](https://github.com/ggml-org/llama.cpp))
and the default models ([Qwen 3.5](https://huggingface.co/unsloth)). On the first install, log out and
back in so GNOME loads the extension.

To remove it: `./scripts/uninstall.sh` (your data is only deleted if you say so).

### Hyprland, Sway, niri (Quickshell)

Outside GNOME the launcher, the spell checker and the assistant run as a [Quickshell](https://quickshell.org)
interface instead of the GNOME extension, with the same screens, keys and settings. `install.sh` picks it by
itself when GNOME isn't running; with Nix, set `programs.clippit.quickshell = true;` (and
`gnomeExtension = false;`).

- `clippit-shell` starts it (the `clippit-shell` user service does it at login). It registers Alt+Space, Alt+C,
  Alt+I, Alt+A, Alt+K and Ctrl+Shift+E with Hyprland or Sway by itself, again after every config reload.
  On niri, bind the keys in its config to `clippit-shell lancador`, `historico`, `ia`, `acoes`, `assistente`,
  `modo_jogo` and `captura`.
- The screenshot tool (`Alt+P`, on by default; `captura = false` frees the key) is a program of its own, `clippit-captura`, so it works
  the same everywhere: Clippit takes the key by itself on GNOME, Hyprland and Sway. On niri, KDE and X11 bind any key
  to `clippit-captura` (or `clippit-shell captura`) in your own config; there it takes the picture with `grim` on
  wlroots compositors and with the desktop portal everywhere else.
- `clippit-wl` reads and edits the focused text field (input-method-v2) and draws the badge next to the
  cursor. Only one input method can run at a time: it doesn't work together with fcitx5 or ibus.
- Needs `quickshell`, `wtype`, `grim`, `wl-clipboard` (the Nix package brings them).
- The compositor must export `WAYLAND_DISPLAY` (and, on Hyprland, `HYPRLAND_INSTANCE_SIGNATURE`) to systemd,
  e.g. `systemctl --user import-environment WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE` at startup.

Differences from GNOME, because the compositor doesn't expose it: the suggestions panel opens at the mouse
(Hyprland) or at the bottom of the window instead of right above the cursor; the reply assistant reads the
whole window as it appears on screen (a notification or another window on top of it ends up in the
screenshot too); scrolling outside the launcher doesn't release it (a click does, on Hyprland); no blur behind
the panels. On Sway 1.12 there is no badge next to the cursor (Sway crashes when it closes); Alt+O still
opens the suggestions. Do Not Disturb needs swaync, mako or dunst; brightness needs brightnessctl.
`clippit-shell estado` shows what it sees (compositor, input method, shortcuts, spell checker).

### Nix and NixOS

The repository is a flake. It has the package, a Home Manager module (recommended: it also sets up the
services, the GNOME extension, the shortcuts and your settings), a NixOS module and a dev shell.

**Try it without installing:**

```bash
nix run github:kaiolabs/Clippit            # opens the settings app
nix shell github:kaiolabs/Clippit          # every clippit-* command in this shell
```

Without flakes enabled, add `--extra-experimental-features 'nix-command flakes'`.

**Home Manager.** Add the input to your `flake.nix`:

```nix
inputs.clippit = {
  url = "github:kaiolabs/Clippit";
  inputs.nixpkgs.follows = "nixpkgs";
};
```

Then, in your Home Manager configuration (with `inputs` passed in `extraSpecialArgs`):

```nix
{ inputs, pkgs, ... }:
{
  imports = [ inputs.clippit.homeManagerModules.default ];

  programs.clippit = {
    enable = true;

    # ~/.config/clippit/corretor.conf: AI, models, spell checker, shortcuts
    settings = {
      device = "auto";
      nomes = [ "Maria Silva" "Maria" ];
      atalho_ia = "<Super>i";
    };

    # ~/.config/clippit/config.toml: history, privacy, OCR, language
    historySettings = {
      general.max_history_items = 500;
      ui.language = "pt";
    };
  };
}
```

Every key of `settings` and `historySettings` is in [docs/configuration.md](docs/configuration.md).
Only the keys you set are written: the settings app keeps working, and those keys go back to the Nix
value on the next `home-manager switch`.

Other options:

| Option | Default | Meaning |
|---|---|---|
| `package` | the flake's package | Use `.override { llama-cpp = pkgs.llama-cpp.override { vulkanSupport = true; }; }` for the AI on the GPU, or `.override { withAI = false; }` to leave the AI out. |
| `gnomeExtension` | `true` | Turn on the GNOME extension (added to the list, your other extensions stay). |
| `historyShortcut` | `"<Alt>c"` | GNOME shortcut for the history; `null` leaves GNOME's shortcuts alone. |
| `freeAltSpace` | `true` | Free Alt+Space (GNOME's window menu) for the launcher. |
| `popupAutostart` | `true` | Start the history popup hidden at login. |
| `doctor` | `true` | Run the doctor every 2 minutes. |

**NixOS only** (no Home Manager): installs the package for every user and starts the services. The
settings stay in the settings app.

```nix
{ inputs, ... }:
{
  imports = [ inputs.clippit.nixosModules.default ];
  programs.clippit.enable = true;
}
```

Or just the package, through the overlay: `nixpkgs.overlays = [ inputs.clippit.overlays.default ];` and
`environment.systemPackages = [ pkgs.clippit ];` (start the services yourself:
`systemctl --user enable --now clippit.service`).

**Development:** `nix develop` gives Rust, the GTK/Tesseract libraries and clippy, so `cargo build`
works like on Ubuntu.

Notes for Nix:

- The AI engine is the `llama-cpp` from nixpkgs (CPU by default). Don't use "install llama.cpp" in the
  settings app: it downloads an Ubuntu build that doesn't run on NixOS. Models are downloaded as usual.
- The GNOME extension declares **GNOME Shell 46–50** in `metadata.json`. The headless smoke test runs on 46 in CI
  and as a non-blocking canary on 47–50 (a red canary does not fail the workflow: look at its colour); only 46
  has been used in a real session. On a newer shell GNOME may refuse to load the extension unless version
  validation is disabled.
- Voice dictation needs `faster-whisper`, which is not in the package.

## AI providers

In **Settings → Artificial intelligence → Cloud and subscriptions** you can enable cloud models
(OpenRouter, OpenAI, Anthropic, Gemini, Groq…), point at an OpenAI-compatible URL or use official CLIs
(Claude Code, Codex). API keys live in the system keyring (or a protected file if no keyring is
available). Cloud use stays **off** until you opt in.

## Privacy

- History, spell checking, voice dictation and OCR run on your computer; chat AI uses local models by
  default.
- The history skips what password managers mark as sensitive, text that looks like a key or a card number and the
  apps you ignore; it can be paused from the top bar icon and is readable only by you. Search by meaning and the
  document index are built from it and deleted along with it.
- While cloud AI is off, none of your content is sent to cloud providers (including terminal chat mode);
  provider usage limits are only refreshed live with cloud on. See [Configuration](docs/configuration.md).
- Cloud providers are only used if you enable them under **Cloud and subscriptions** and assign them to a task.
- The internet is also used when you ask (web search, news, exchange rates, weather) and to download
  models.
- The AI never reads files that look like keys or passwords. On the launcher, anything that changes your
  system through Clippit's tools (moving files, killing a program, running a command) waits for **Run**.
  With Codex or Claude Code in the chat, the agent asks for approval (**Permit** / **Deny**) before changes
  at the "ask approval" access level; **Enter** only approves after a 0.6 s pause.
- **External agents (MCP)** are off until you turn them on; they only read (history and documents, each its own
  switch), never see lines that look like secrets, and every read is logged in **O que a IA fez**.
- **Global dictation and OCR by region** are off until you turn them on, and their keys are only reserved while
  they are on. The recording and the screenshot live for seconds in a folder only you can read and are deleted
  right after; the text that comes out goes through the clipboard, so the history can keep it under the usual
  privacy rules. The one exception to "runs on your computer": if you also turn on cleanup of dictated text and
  the chat uses a cloud model, that text is sent to the provider. These features, the developer toolbox and the
  browser search exist only in the GNOME extension for now.
- The **screenshot tool** is on by default but does nothing until you press its key (`Alt+P`); with `captura = false`
  (**Settings → General → Screenshot**) it is off and the key is free for other programs. The picture of the screen
  lives in memory and, for a moment, in a folder only you can read (deleted right after); there is no upload and no
  share link. Mosaic and black bars really replace the pixels under them in the image that comes out (`Ctrl+Z`
  undoes them only until you copy or save). Reading the text and hiding sensitive data run on your computer
  (Tesseract); **Ask the AI** and **Translate** show first whether the question goes to a local model or to a cloud
  provider, and a cloud provider only receives the selected image after you click to send it. What you copy is a
  normal image on the clipboard, so the history can keep it under the usual rules (`privacy.enable_image_capture`).
- **Browser search** is off until you turn it on; it only reads your bookmarks (and, if you choose, history),
  drops URLs that carry credentials or tokens, and never copies anything into the clipboard history.
- The **history vault** keeps API keys and passwords in an encrypted file instead of the clipboard history
  (XChaCha20-Poly1305, key from your passphrase with Argon2id). It protects against someone reading your disk or a
  backup of it. It is **not** encryption of the whole history, it holds text only, there is no passphrase recovery,
  and while it is unlocked another program running as you can still ask the daemon for its contents (it locks
  itself when idle, when the screen locks and on suspend). **Mover para o cofre** erases the original everywhere in
  Clippit (pinned items and history rows) with SQLite secure delete, which is best effort on SSDs and
  copy-on-write filesystems. It exists in the GNOME extension and in **Settings → Privacy → Vault**.

## Documentation

- [Contributing](CONTRIBUTING.md) — how the project is organized, how to run it in development, the
  scripts, the rules for code, commits and pull requests.
- [Configuration](docs/configuration.md) — every setting in `config.toml` and `corretor.conf`.
- [Changelog](CHANGELOG.md)

## License

[MIT](LICENSE)
