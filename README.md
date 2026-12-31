<div align="center">

<img src="assistant/desktop/icon.png" width="96" alt="RSP">

# RSP

**Slack, your code and an assistant that works on your computer, in one Windows app.**

[![Download rsp.exe](https://img.shields.io/badge/Download-rsp.exe-a34727?style=for-the-badge)](https://github.com/Tamnemng/Rust-Supporter/releases/latest/download/rsp.exe)

<img src="docs/images/rsp-slack.png" width="880" alt="A Slack chat with a reply the assistant has prepared">

<sub>All names, messages and codes in the pictures are made up. The app itself is in Vietnamese.</sub>

</div>

## What it does

**Without an AI connected, RSP is a Slack client.** Channels, direct messages, threads, activity, files, huddles, search, emoji. You choose what the left rail shows, the colours and the wallpaper. Open chats side by side (Ctrl+click) or in more windows (Ctrl+Shift+N).

**With an AI connected, it also has an assistant that:**

- **Reads Slack for you.** Who needs what, what is urgent and what waits for your decision, each with a reply ready to send.
- **Suggests replies as you type.** Tab takes the suggestion. Nothing is sent by itself unless you switched that on for the chat.
- **Hands work to the right repository.** Questions about code and fixes go to an agent opened inside that repository, so it uses the skills, instructions and tools kept there. The assistant itself never edits code.
- **Gets the rest done.** Fixes land on a separate branch, pull requests are opened, and it clicks and types on the screen when an app needs it.
- **Takes a job over completely.** When something is unclear it asks the right person, sleeps while it waits, and goes on when they answer. You only review the code.
- **Runs several jobs at once,** up to six, also in the same repository, on one board. A Stop button halts any of them and keeps what is done.
- **Learns how you work.** Teach it a skill through an interview, or bring your Claude Code skills along.

**It still asks you** before it merges, deploys, writes to a database, pushes to a shared branch or deletes something hard to get back. You set what each person may ask for and which repositories it may touch.

<img src="docs/images/rsp-jobs.png" width="880" alt="The board with running, sleeping and waiting jobs">

### Code

The Code page is hidden at first. Turn it on under *Cài đặt > Giao diện > Trang Code*.

Files, search, changes side by side, commits, branches, history and who wrote each line.

<img src="docs/images/rsp-code.png" width="880" alt="A changed file compared side by side">

### Files

Excel, Word, PowerPoint, PDF, 3D models, HTML, Markdown, pictures, audio and video open inside the app. A file somebody sent you is shown in a closed frame: its scripts do not run and it loads nothing from the internet.

<img src="docs/images/rsp-files.png" width="720" alt="A spreadsheet open in the viewer">

## Install

You need 64-bit Windows 10 or 11.

1. Download [`rsp.exe`](https://github.com/Tamnemng/Rust-Supporter/releases/latest/download/rsp.exe) and open it. It installs itself without administrator rights and starts with Windows.
2. Press **Đăng nhập Slack** and sign in.
3. For the assistant, press **Trợ lý** in the left rail and connect an AI.

> **"Windows protected your PC"?** The file has no paid signature, so Windows warns about it. Press *More info*, then *Run anyway*. GitHub builds every version from the source in this repository.

> **About Slack.** RSP uses your own Slack sign-in, as a browser does. Slack does not officially support this, and your company's Slack administrators may see the session. Check your company's rules first.

## Which AI

| | How it connects |
| --- | --- |
| Claude | Claude Code with your own account, or an API key |
| Codex, Antigravity | their own command-line programs, with your own account |
| Gemini, OpenAI-compatible services, local models | API key and address |

You choose what each one is used for. If the first one fails or runs out, the next takes over and the app tells you. Signing in happens in each maker's own program. For an app you share or sell to others, use API keys.

Claude is the most used of these. The others are new and less tested.

## Phone and other computers

- **Phone.** The Android app shows jobs, chats and approvals. Pair it with a QR code under *Cài đặt > Máy khác và điện thoại*.
- **Two computers with the same Slack account** find each other. You compare six digits once, then choose the one that works. The assistant acts only there, whichever computer you sit at. They connect straight to each other through [iroh](https://github.com/n0-computer/iroh), or over its public relay when no direct way opens, with nothing to install and end-to-end encrypted. This is new and has not been tried on many setups yet.

Reaching your computer from the phone or a browser works best with [`cloudflared`](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/) installed. The contents are encrypted between your devices.

## Your data

- Messages, jobs and memory stay on your computer, in `%LOCALAPPDATA%\deskdive-assistant`.
- What the assistant has to understand is sent to the AI you connected.
- The Slack sign-in stays in the app's own Slack page. API keys are kept in Windows Credential Manager.

More in [`assistant/README.md`](assistant/README.md) (Vietnamese).

## Updates

When there is a new version the app shows what is new and a **Cập nhật** button. It waits for running work, and goes back to the earlier version if the new one does not start. To remove RSP: *Settings > Apps > RSP*. Your data stays.

## For developers

| Folder | What it is |
| --- | --- |
| [`assistant/desktop`](assistant/desktop) | `rsp.exe`: window, installer, updates |
| [`assistant`](assistant) | the assistant in the background and the pages (`web/`) |
| [`assistant/android`](assistant/android) | the Android app |
| root | DeskDive, which controls mouse and keyboard ([original README](docs/DESKDIVE.md)) |

A push to `main` builds and publishes a version ([`rsp.yml`](.github/workflows/rsp.yml)). Changes to only `.md` files, `docs/` or `assets/` do not. The first section of [`docs/CHANGELOG.md`](docs/CHANGELOG.md) is what users read about it.

To build it yourself (Rust 1.89 or later, PowerShell, in the root folder):

```powershell
cargo build --release
cargo build --release --manifest-path assistant/Cargo.toml
New-Item -ItemType Directory -Force parts
Copy-Item target/release/deskdive.exe, assistant/target/release/deskdive-assistant.exe parts
$env:RSP_PARTS = (Resolve-Path parts).Path
cargo build --release --manifest-path assistant/desktop/Cargo.toml   # assistant/desktop/target/release/rsp.exe
```

## Credits and licence

Built on [lymvista/DeskDive](https://github.com/lymvista/DeskDive) (MIT or Apache-2.0), with changes. The Slack part began from [DangerBlack/slaq](https://github.com/DangerBlack/slaq) (MIT). Other parts are listed in [`NOTICE`](NOTICE) and [`THIRD_PARTY_LICENSES`](THIRD_PARTY_LICENSES). Not affiliated with or endorsed by Slack, Anthropic, OpenAI or Google.

Source in this repository: [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
