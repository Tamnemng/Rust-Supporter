<div align="center">

<img src="assistant/desktop/icon.png" width="96" alt="RSP">

# RSP

**Slack, việc cần làm và một trợ lý tự thao tác máy tính, trong một app Windows.**

[![Tải rsp.exe](https://img.shields.io/badge/T%E1%BA%A3i-rsp.exe-a34727?style=for-the-badge)](https://github.com/Tamnemng/Rust-Supporter/releases/latest/download/rsp.exe)

<img src="docs/images/rsp-slack.png" width="880" alt="Chat Slack ở giữa, trợ lý bên phải với câu trả lời soạn sẵn">

<sub>Mọi tên người, tin nhắn và mã đơn trong ảnh đều là dữ liệu giả.</sub>

</div>

## RSP làm gì

- **Đọc Slack giúp bạn.** Ai nhờ gì, việc nào gấp, việc nào chờ bạn quyết đều gom vào một chỗ, kèm câu trả lời soạn sẵn.
- **Làm việc thay bạn.** Trả lời câu hỏi, đọc code, sửa code trên nhánh riêng, tạo PR, bấm và gõ trên màn hình.
- **Giao 100%.** Bật cho một chat, một việc hoặc tất cả. Chưa rõ thì trợ lý tự hỏi người ta tới khi rõ rồi mới làm, bạn chỉ duyệt code.
- **Slack ngay trong app.** Chat riêng, kênh, thread, ảnh, file, emoji, tìm tin. Tin gửi bằng tên bạn có nhãn cho biết ai viết: AI trả lời, AI soạn bạn duyệt, hay bạn tự viết.
- **Vẫn hỏi bạn** trước khi merge, deploy, ghi database, push lên nhánh chung hoặc xoá thứ khó lấy lại.

<img src="docs/images/rsp-viec.png" width="880" alt="Danh sách việc và một việc đang chờ duyệt câu trả lời">

## Cài

Cần Windows 10 hoặc 11 (64-bit) và một tài khoản Claude dùng được Claude Code.

1. Tải [`rsp.exe`](https://github.com/Tamnemng/Rust-Supporter/releases/latest/download/rsp.exe) và mở lên. App tự cài vào máy, tạo icon ngoài màn hình và chạy cùng Windows. Không cần quyền quản trị.
2. Trả lời vài câu, rồi bấm cài những thứ máy còn thiếu ngay tại đó.
3. Vào mục **Slack**, bấm **Nối Slack** và đăng nhập.

<img src="docs/images/rsp-cai-dat.png" width="560" alt="Màn hình cài đặt lần đầu">

> **Windows báo "Windows protected your PC"?** File chưa có chữ ký số trả phí nên Windows nhắc với mọi app mới. Bấm *More info*, rồi *Run anyway*. Mỗi bản do GitHub build thẳng từ source trong repo này, mã SHA-256 ghi ở trang [Releases](https://github.com/Tamnemng/Rust-Supporter/releases).

> **Về Slack:** app dùng phiên đăng nhập của chính bạn, giống trình duyệt. Đây không phải cách Slack chính thức hỗ trợ và quản trị Slack của công ty có thể thấy phiên này. Hỏi quy định công ty trước khi nối. Không nối thì trợ lý vẫn đọc tin qua thông báo Windows.

## Cập nhật

App tự xem có bản mới mỗi giờ. Có thì hiện nút **Cập nhật** ở góc dưới bên trái: bấm một lần, app tải về, kiểm tra đúng file GitHub đã build, chờ việc đang chạy xong rồi đổi bản. Bản mới không chạy được thì bản cũ tự trở lại.

Đóng cửa sổ thì RSP vẫn chạy cạnh đồng hồ. Gỡ: *Settings > Apps > RSP*. Dữ liệu và trí nhớ được giữ lại trong `%LOCALAPPDATA%\deskdive-assistant`.

## Dữ liệu của bạn nằm ở đâu

Tin nhắn, việc và trí nhớ nằm trên máy bạn. Nội dung cần đọc hiểu được gửi tới Claude bằng tài khoản của bạn. Phiên đăng nhập Slack chỉ nằm trong Windows Credential Manager. Khi máy có `cloudflared`, điện thoại và máy khác vào được qua đường hầm riêng, nội dung đã mã hoá. Chi tiết ở [`assistant/README.md`](assistant/README.md).

## Cho người sửa code

| Thư mục | Là gì |
| --- | --- |
| [`assistant/desktop`](assistant/desktop) | `rsp.exe`: cửa sổ, cài đặt, cập nhật |
| [`assistant`](assistant/README.md) | trợ lý chạy nền và trang giao diện (`web/`) |
| [`assistant/android`](assistant/android) | app Android |
| thư mục gốc | DeskDive, phần điều khiển chuột và bàn phím ([README gốc](docs/DESKDIVE.md)) |

Push lên `main` là GitHub tự build và ra bản mới ([`rsp.yml`](.github/workflows/rsp.yml)). Số cuối của phiên bản tự tăng, hai số đầu lấy từ `assistant/desktop/Cargo.toml`. Chỉ sửa file `.md`, `docs/` hoặc `assets/` thì không ra bản mới.

Build trên máy (Rust 1.89 trở lên, PowerShell, chạy ở thư mục gốc):

```powershell
cargo build --release
cargo build --release --manifest-path assistant/Cargo.toml
New-Item -ItemType Directory -Force parts
Copy-Item target/release/deskdive.exe, assistant/target/release/deskdive-assistant.exe parts
$env:RSP_PARTS = (Resolve-Path parts).Path
cargo build --release --manifest-path assistant/desktop/Cargo.toml   # assistant/desktop/target/release/rsp.exe
```

## Nguồn và giấy phép

RSP dựng trên [lymvista/DeskDive](https://github.com/lymvista/DeskDive) (MIT hoặc Apache-2.0), có sửa. Giao diện Slack tham khảo [DangerBlack/slaq](https://github.com/DangerBlack/slaq) (MIT), emoji lấy từ [iamcal/emoji-data](https://github.com/iamcal/emoji-data) (MIT). Xem [`NOTICE`](NOTICE) và [`THIRD_PARTY_LICENSES`](THIRD_PARTY_LICENSES). Không thuộc và không được Slack hay Anthropic bảo trợ.

Source trong repo này: [MIT](LICENSE-MIT) hoặc [Apache-2.0](LICENSE-APACHE).
