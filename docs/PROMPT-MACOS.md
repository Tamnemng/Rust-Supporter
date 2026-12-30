# Prompt: đưa RSP lên macOS

Dành cho Claude Code chạy trên máy Mac, mở ngay trong repo này. Người dùng chỉ cần nhắn: *"Đọc docs/PROMPT-MACOS.md rồi làm theo."*

## Việc cần làm

RSP hiện chỉ chạy trên Windows. Hãy làm cho nó build và chạy được trên macOS, ra `RSP.app` đóng trong `RSP.dmg`, và để GitHub tự build bản Mac cùng lúc với bản Windows. **Bản Windows phải giữ nguyên hành vi.**

Trả lời người dùng bằng tiếng Việt, ngắn, dễ hiểu.

## Trước khi viết code

1. Kiểm máy: `xcode-select -p`, `rustc --version` (cần 1.91 trở lên), `git --version`, `uname -m`. Thiếu thì chỉ người dùng lệnh cài và chờ họ đồng ý.
2. Đọc `README.md`, `docs/architecture.md`, `docs/macos.md`, `.github/workflows/rsp.yml`, rồi phần chú thích ở đầu các file nêu bên dưới.
3. Tạo nhánh `macos`. Không làm trên `main`.
4. Đưa người dùng một kế hoạch ngắn rồi bắt đầu.

## Repo gồm gì

| Thư mục | Là gì | Trên macOS |
| --- | --- | --- |
| gốc | DeskDive, điều khiển chuột và bàn phím | Đã có sẵn code macOS (`src/desktop/macos`). Build thử trước, thường không phải sửa |
| `assistant` | Trợ lý chạy nền và các trang trong `web/` | Phải chuyển |
| `assistant/desktop` | Cửa sổ RSP, cài đặt, cập nhật (tao + wry) | Phải chuyển |
| `assistant/android` | App điện thoại | Không đụng |

Ba phần là ba crate riêng, không chung workspace. Phần `web/` dùng chung cho mọi hệ máy.

## Những chỗ gắn với Windows

Tìm thêm bằng: `grep -rnE "windows::|os::windows|creation_flags|raw_arg|LOCALAPPDATA|powershell|taskkill|explorer|notepad|\.exe|HKCU" assistant/src assistant/desktop/src`

**`assistant/`**
- `Cargo.toml`: đưa `windows`, `clipboard-win`, `tauri-winrt-notification` vào `[target.'cfg(windows)'.dependencies]`. `keyring` dùng `windows-native` trên Windows và `apple-native` trên Mac.
- `src/line.rs`: hai named pipe nối với RSP. Trên Mac dùng Unix socket trong thư mục dữ liệu, thư mục quyền `0700`, socket `0600`, và kiểm đầu kia cùng người dùng. Giữ nguyên cách nói chuyện và bước chào bằng khoá.
- `src/job.rs`: gom một chương trình và mọi thứ nó mở ra để dừng là dừng hết. Trên Mac dùng process group. Trợ lý thoát đột ngột thì các tiến trình con cũng phải dừng, không để sót.
- `src/toasts.rs`: đọc thông báo Windows. macOS không cho app đọc thông báo của app khác, nên phần này là "không có trên máy này", không báo lỗi. Tin Slack đã đi thẳng qua RSP nên không mất tin.
- `src/sender.rs`: gõ tin qua cửa sổ app Slack, là đường cũ. **Không chuyển sang Mac.** Gửi tin chỉ đi qua `src/slack.rs` và `src/line.rs`. Riêng mấy hàm nhỏ như `locked()` và `running()` thì cần bản Mac.
- `src/main.rs`: `data_dir()` thành `~/Library/Application Support/deskdive-assistant`; `autostart` thành LaunchAgent trong `~/Library/LaunchAgents`.
- `src/claude.rs`, `brains.rs`, `gate.rs`, `setup.rs`, `usage.rs`, `sessions.rs`, `desk.rs`, `hands.rs`, `devices.rs`, `log.rs`: tìm chương trình, mở terminal, cờ ẩn cửa sổ, đường dẫn. App mở từ Finder không có `PATH` của terminal, nên phải tự tìm `claude` và `git` ở `~/.local/bin`, `/opt/homebrew/bin`, `/usr/local/bin`.
- Các luật chặn lệnh nguy hiểm và chặn đường dẫn (`src/kit.rs`, `src/rights.rs`, `src/confirm.rs`, `src/claude.rs`) phải đúng cả với đường dẫn và lệnh kiểu Unix, kể cả symlink. Thêm test riêng cho Mac.

**`assistant/desktop/`**
- `build.rs`: đóng gói `deskdive-assistant.exe` và `deskdive.exe`. Trên Mac tên không có `.exe`, và `winresource` chỉ dùng cho Windows.
- `src/line.rs`: đầu bên này của đường nối, đổi cùng `assistant/src/line.rs`.
- `src/sys.rs`, `src/bubble.rs`: các lời gọi Win32, cần bản AppKit tương ứng.
- `src/install.rs`: trên Mac không tự chép vào Registry. App nằm trong `/Applications`, hai chương trình con nằm trong bundle.
- `src/update.rs`: hiện chỉ tìm `rsp.exe`. Bản Mac tìm `RSP.dmg`, vẫn kiểm sha256 từ GitHub và chỉ nhận link đúng repo này.
- `src/signin.rs`: đăng nhập Slack trong webview. Mac dùng WKWebView, dữ liệu phải còn sau khi tắt mở.
- `src/main.rs`: menu chuẩn của Mac (Cmd+C, Cmd+V, Cmd+Q cần menu Edit và App mới chạy), biểu tượng trên thanh menu, bấm ✕ thì ẩn, bấm Dock thì hiện lại. Chữ "Mở cùng Windows" đổi theo máy.
- Trong `web/`, phím tắt Ctrl trên Mac nhận thêm Cmd.

Cách tổ chức: mỗi chỗ khác nhau tách thành `windows.rs` và `macos.rs` cùng tên hàm, chọn bằng `#[cfg]`. Đừng rải `#[cfg]` khắp nơi.

## Thứ tự làm

1. Build DeskDive ở gốc.
2. `assistant` biên dịch được, rồi test qua.
3. `assistant/desktop` biên dịch được, rồi test qua.
4. Đóng `RSP.app` và `RSP.dmg`.
5. Người dùng mở thử, đăng nhập Slack.
6. GitHub Actions.

Xong mỗi bước thì commit và báo một dòng.

## Đóng gói

- `Info.plist` phải có câu xin quyền micro và camera (gọi nhóm). Quay màn hình và Trợ năng (Accessibility) là quyền DeskDive cần, người dùng tự bật trong System Settings, app chỉ hướng dẫn.
- Làm cho Apple Silicon trước. Có thể thì gộp thêm Intel bằng `lipo`.
- Chưa có tài khoản Apple Developer thì ký tạm: `codesign --force --deep -s - RSP.app`. Nói rõ với người dùng: máy khác mở lần đầu sẽ bị chặn, phải vào System Settings > Privacy & Security bấm Open Anyway, và có thể phải cấp lại quyền sau mỗi lần cập nhật. Muốn hết thì cần chứng chỉ Developer ID và notarize.

## GitHub Actions

Sửa `.github/workflows/rsp.yml`:
- Thêm job `macos-latest` build ra `RSP.dmg`, dùng chung số phiên bản với bản Windows.
- Chỉ phát hành sau khi cả hai bản đều build xong, trong cùng một release có `rsp.exe` và `RSP.dmg`.
- Tên file `rsp.exe` giữ nguyên, vì các máy Windows đang cập nhật theo tên đó.

## Luật không được phá

- Token và cookie Slack không bao giờ rời trang Slack, không vào log, không vào file.
- Không nhúng giao diện web của Slack làm giao diện RSP. Trang Slack thật chỉ để đăng nhập, sau đó ẩn đi. Không giả user agent. Nếu Slack không chạy trong WKWebView thì dừng và hỏi người dùng.
- Không mở, không bấm, không gõ vào app Slack gốc.
- Khi thử với Slack thật: chỉ đọc. **Không gửi, sửa hay xoá tin nào.** Muốn thử gửi thì dùng Slack giả trong bộ test.
- Tin của người khác không tự dẫn tới điều khiển máy hay quyền đầy đủ. Merge, deploy, ghi database, xoá thứ khó lấy lại luôn hỏi chủ.
- Không commit khoá, mật khẩu, `config.toml`, tên công ty, tên người hay email. Repo này công khai.

## Kiểm tra trước khi báo xong

- `cargo clippy --all-targets -- -D warnings` và `cargo test` ở `assistant`; `cargo test` ở `assistant/desktop`. Test nào chỉ có nghĩa trên Windows thì đánh dấu `#[cfg(windows)]` và liệt kê ra, không xoá.
- Bản Windows vẫn build: chạy workflow trên nhánh `macos` với phần phát hành tắt đi, hoặc nhờ người dùng build thử trên máy Windows.
- Mở `RSP.app` từ Finder, không phải từ terminal: vào được, đăng nhập Slack, đọc tin, xem file, mở phần Code, trợ lý thấy Claude Code, giao một việc nhỏ trong một repo thử, bấm Dừng thì dừng hẳn, tắt mở lại vẫn còn đăng nhập.
- Nói thẳng phần nào chưa thử được.

## Đẩy lên GitHub

1. Cập nhật `README.md` (tiếng Anh: cách cài trên Mac, cách build) và phần đầu `docs/CHANGELOG.md` (tiếng Việt, câu ngắn cho người dùng).
2. Đẩy nhánh `macos` và mở pull request vào `main`.
3. **Không tự merge và không đẩy thẳng vào `main`.** Mỗi lần `main` đổi code là mọi máy đang dùng RSP nhận bản mới. Người dùng xem rồi tự merge.
