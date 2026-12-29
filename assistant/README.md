# Trợ lý DeskDive

> Dùng trên máy tính thì chỉ cần app **RSP** (`rsp.exe`), nó tự cài trợ lý này: xem [README ở thư mục gốc](../README.md). Phần dưới dành cho người chạy trợ lý bằng dòng lệnh, dùng app điện thoại hoặc sửa code.

App điện thoại để giao việc, đọc và trả lời tin Slack, duyệt việc và prompt Claude trên máy tính.
Không cần Slack app. Máy tính này tự làm máy chủ: điện thoại nối thẳng tới nó qua đường hầm Cloudflare (miễn phí, không cần tài khoản, không giới hạn số tin), tin được mã hoá đầu cuối. Cần có chương trình cloudflared trên máy.

## Cài

1. Chép `DeskDive.apk` sang điện thoại Android (8.0 trở lên) và cài. Bản mới cài đè lên bản cũ.
2. Trên máy tính, trong PowerShell:

```powershell
cd C:\deskdive\assistant      # thư mục bạn để source
.\target\release\deskdive-assistant.exe pair     # hiện mã QR, chỉ cần lần đầu
.\target\release\deskdive-assistant.exe start    # chạy nền
.\target\release\deskdive-assistant.exe autostart on   # tuỳ chọn: tự chạy khi đăng nhập Windows
```

Lệnh khác: `web` (bản web), `stop`, `status`, `setup`, `doctor`, `check`, `pair new` (đổi khoá khi mất điện thoại, rồi `stop` và `start` lại),
`try-send "Tên"` (gõ thử vào Slack rồi xoá, không gửi). Log: `%LOCALAPPDATA%\deskdive-assistant\assistant.log`, có giờ, không ghi nội dung tin; quá 1 MB thì chuyển sang `assistant.old.log`.

## Người mới, máy mới

Dùng được cho mọi nghề, không cần biết lập trình và không cần có thư mục code.

Cần có:

- Windows 11, Slack cho máy tính đã đăng nhập và đã bật thông báo Windows. Điện thoại Android 8.0 trở lên.
- Claude Code đã đăng nhập, bằng tài khoản của chính bạn. Cài trong PowerShell: `irm https://claude.ai/install.ps1 | iex`, rồi gõ `claude` để đăng nhập. Hoặc cài tiện ích Claude Code trong VS Code.
- cloudflared, nên có: `winget install --id Cloudflare.cloudflared`. Thiếu thì tin đi qua ntfy.sh, có giới hạn mỗi ngày.
- Git, chỉ khi muốn trợ lý sửa code.

Các bước:

1. Cài `DeskDive.apk` trên điện thoại.
2. Để `deskdive-assistant.exe` và `install.ps1` vào cùng một thư mục (thêm `deskdive.exe` nếu muốn điều khiển màn hình). Mở PowerShell ở đó:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1 -WhatIf      # xem trước, không đổi gì
powershell -ExecutionPolicy Bypass -File .\install.ps1 -Autostart   # cài thật
```

Nó chép chương trình vào `%LOCALAPPDATA%\Programs\DeskDiveAssistant`, hỏi vài câu (tên, tên trên Slack, nghề, thư mục làm việc, giờ tóm tắt), hiện mã QR để ghép điện thoại rồi chạy nền. Không cần quyền quản trị.

- Còn thiếu gì: `deskdive-assistant.exe doctor`. Lệnh này chỉ xem, không gửi và không sửa gì.
- Làm lại cấu hình: `deskdive-assistant.exe setup`. Nó hỏi trước khi thay, giữ bản cũ thành `config.toml.bak`, rồi cần `stop` và `start` lại.
- Bản mới: chạy lại `install.ps1` ở thư mục có bản mới. Cấu hình và dữ liệu giữ nguyên.
- Gỡ: `install.ps1 -Uninstall`, dữ liệu được giữ. Thêm `-RemoveData` thì xoá cả cấu hình, lịch sử và khoá ghép.
- Mỗi tài khoản Windows chỉ chạy một trợ lý.

**Cấu hình nằm ở đâu.** Trợ lý dùng file đầu tiên tìm thấy: file ghi trong biến môi trường `DESKDIVE_CONFIG` (đã ghi thì chỉ dùng file đó), `config.toml` cạnh file chạy, `%LOCALAPPDATA%\deskdive-assistant\config.toml`, cuối cùng là thư mục đã build ra nó.

| Mục | Ý nghĩa |
|---|---|
| `owner` | Tên bạn. Chữ cuối được hiểu là tên gọi tắt |
| `names` | Các tên của bạn trên Slack |
| `job` | Nghề hoặc việc chính, ví dụ `"kế toán"`. `""` là không nói. Không ghi mục này mà có `repo_roots` thì coi là lập trình viên, như các bản trước |
| `repo_roots` | Thư mục làm việc, để `[]` nếu không có. Thư mục không có repo git nào bên trong thì được dùng nguyên cả thư mục: chỉ khi chính bạn nhờ Claude mới được chỉ tới đó, tin của người khác thì không |
| `claude_path` | Đường dẫn `claude.exe`. Bỏ trống thì tự tìm: bản mới nhất trong VS Code, `%USERPROFILE%\.local\bin`, rồi PATH |
| `cloudflared` | Đường dẫn `cloudflared.exe`. Bỏ trống thì tự tìm trong Program Files, rồi PATH |

## Đội trợ lý và mọi loại việc

Có sẵn sáu trợ lý: Thư ký, Lập trình, Nghiên cứu, Soạn thảo, Dữ liệu, Vận hành máy. Bạn sửa mô tả, tắt bớt hoặc thêm người mới (tối đa 20). Mỗi việc tự chọn một trợ lý; muốn chỉ định thì nhắn "giao cho Nghiên cứu ...". Mô tả chỉ đổi cách làm, không nới lỏng quy tắc an toàn.

Ngoài code và tin nhắn, giao được việc tìm hiểu, so sánh, viết, dịch, lập kế hoạch, phân tích file. Việc này chạy trong thư mục riêng `%LOCALAPPDATA%\deskdive-assistant\work\t<số việc>`, tìm được trên web, và chỉ thấy bản sao của file bạn ghi đường dẫn đầy đủ (tối đa 10 file, 50 MB, không lấy file mật khẩu hay khoá). File gốc không bị sửa. Chỉ lời của bạn mới bắt đầu được việc này; người khác nhờ thì trợ lý hỏi bạn trước.

## Bốn tab

Ô nhắn ở các tab đều là giao việc cho trợ lý. Cuộc trò chuyện với trợ lý mở từ dòng *Trò chuyện với trợ lý* trong tab Việc. Ví dụ: "xem giúp lỗi tồn kho ở kho-fe", "nhắn anh Trọng là mai em gửi", "3h chiều nhắc tôi gọi Ny", "gọi anh Trọng là anh, xưng em", "mở Excel trên máy", "quên 3".

- **Việc**: ai nhờ gì, ai tag, bug nào, xếp theo *Cần bạn quyết*, *Đang làm*, *Để biết*, *Đã xong*. Mở một việc để xem kế hoạch, duyệt, gửi, push. Hoặc nhắn cách làm ("vô phiên kho-ai nhờ nó tạo PR", "trả lời là mai xong"): lời dặn rõ ràng thì nó làm luôn, khỏi bấm duyệt; bạn chỉ hỏi hoặc đòi xem kế hoạch thì nó chờ. Gõ "làm đi", "gửi đi", "push" cũng như bấm nút. Nhắn khi việc đang chạy cũng được: phiên Claude đọc ngay sau bước đang làm, việc sửa code thì làm tiếp ở lượt sau.
  - Mỗi việc có mức ưu tiên *gấp, cao, thường, thấp* kèm lý do, do Claude đánh giá từ nội dung tin (production lỗi, có người bị chặn, hạn gần). Việc gấp đứng đầu danh sách và trong bản tóm tắt. Đánh giá có thể sai, nhất là khi tin không nói hạn.
  - Việc bạn chưa trả lời thì được nhắc lại, từ 8:00 tới 21:30: việc gấp sau 30 phút, cao sau 2 giờ, thường sau 4 giờ, thấp thì không nhắc. Mỗi lần thẻ đổi thì nhắc nhiều nhất một lần.
  - Tin trong nhóm có nhắc tên bạn (`names` trong `config.toml`), hoặc đụng tới việc bạn đang làm, thì trợ lý hỏi bạn thay vì chỉ để biết.
  - Trợ lý hỏi mà đã có sẵn kế hoạch thì thẻ có nút *Đồng ý, làm đi*.
- **Slack**: từng người, từng kênh. Chat riêng thì gõ là máy tính nhắn thay bạn. Kênh và nhóm chỉ xem; muốn trả lời thì mở việc của thread đó, câu trả lời vào đúng thread.
- **Claude**: các phiên Claude Code trên máy. Chạm để nhắn tiếp, hoặc *Phiên mới* ở bất kỳ thư mục nào. Đang mở phiên hay việc nào thì thấy từng bước nó làm (chạy lệnh gì, đọc file nào) sau khoảng 1 giây; không mở thì 5 giây một lần. Qua đường dự phòng thì chậm hơn. Mật khẩu, khoá trong lệnh được che, nhưng máy chỉ đoán theo hình dạng nên có thể sót.

- **Lịch**: hẹn, họp, việc cần làm, nhắc giờ. Thêm sửa ngay trong tab, hoặc nhắn: "mai 3h chiều họp với anh Trọng, nhắc trước 30p", "9h sáng mai nhắc tôi gọi Ny", "thứ 2 tới thứ 6 9h daily", "dời họp Lan qua 4h", "xoá lịch khám răng". Gõ "lịch", "lịch mai", "lịch tuần" thì có ngay, không cần Claude. Xoá nhầm thì nhắn "khôi phục lịch 5".
  - Chuông reo từ chính điện thoại, nên máy tính tắt hay mất mạng vẫn reo. Máy tính nhắc thêm một lần trên màn hình.
  - Hẹn trùng giờ thì được báo. Người khác hẹn giờ qua Slack thì việc đó có nút *Thêm vào lịch*; không bấm thì không vào lịch.
  - 7:30 sáng gửi lịch trong ngày và việc chờ bạn, 17:30 gửi tóm tắt và lịch ngày mai (`brief`, `digest`).
  - Lịch này nằm trên máy tính của bạn, chưa nối với Google Calendar hay Outlook.

Gõ `/` để mở danh sách lệnh: *tóm tắt*, *phiên mới*, *trạng thái*, *trí nhớ*, *tải lại*, *tắt mọi tự động* (tắt ngay mọi thứ tự chạy), *máy tính* (máy còn nghe không, còn gửi được bao nhiêu tin).

**Mức dùng tài khoản và ngữ cảnh.** Số nào cũng do Claude Code trên máy báo, không đoán, và xem không tốn lượt dùng.
Mức dùng 5 giờ và tuần cập nhật sau mỗi lượt trợ lý chạy, hoặc khi bạn mở xem; bạn làm trực tiếp trong VS Code thì chỉ thấy khi mở xem.
Ngữ cảnh là số token phiên đang giữ ở câu trả lời gần nhất, đọc từ bản ghi phiên trên máy, có cả phiên mở trong VS Code. Phiên mới, hoặc vừa tự rút gọn, thì chưa có số cho tới câu trả lời kế tiếp. Claude có thể tự rút gọn sớm, khi ngữ cảnh chưa đầy.

**Trí nhớ và tự học.** Trợ lý nhớ điều bạn dặn ("nhớ: ...", hoặc mục *Trí nhớ*). Nó cũng rút ra thói quen từ chính thao tác của bạn: câu bạn sửa trước khi gửi, kế hoạch bạn duyệt hay bỏ, lời bạn dặn. Đủ khoảng 8 lần thì hỏi Claude một lượt nhỏ, nhiều nhất 6 giờ một lần, và báo bạn đã đoán được gì.
Điều nó đoán chỉ dùng cho giọng văn và cách làm, lời bạn dặn luôn thắng, và không bao giờ thay cho một lần duyệt. Bạn xoá thì nó không học lại. Tắt tự học thì các thao tác đã ghi cũng xoá.
Ghi nhớ ngắn (tới 2000 ký tự) thì đưa hết vào mỗi lượt. Dài hơn thì câu nói về riêng một người hay repo chỉ vào lượt có nhắc người hay repo đó; câu dặn chung luôn có mặt.
Số token là số Claude Code báo ở cuối mỗi lượt; lượt bị dừng giữa chừng và phần của agent con thì không có trong đó.

Duyệt, gửi, kết thúc và trả lời làm được ngay trên thông báo. Push chỉ bấm trong app.

## Bản web

Dùng song song với app: duyệt việc, chat với trợ lý, đọc và trả lời Slack, phiên Claude, lịch, đội trợ lý, trí nhớ. Bấm ở bên nào thì bên kia cũng đổi theo. Lời bạn gõ trên web thì app không hiện, nhưng câu trả lời thì có.

- **Ngồi ở máy này:** chạy `deskdive-assistant.exe web`. Trình duyệt tự mở, địa chỉ cố định nên lưu lại được.
- **Ở máy khác hoặc điện thoại:** nhắn "bản web" cho trợ lý, hoặc trong app gõ `/máy tính` rồi chọn *Lấy link bản web*. Link này đổi mỗi khi trợ lý khởi động lại, lúc đó xin link mới.
- **Ai có link là điều khiển được trợ lý.** Đừng gửi cho ai, đừng mở trên máy dùng chung. Dùng xong ở máy lạ thì bấm *Quên trình duyệt này*.
- Lộ link: `deskdive-assistant.exe web new` đổi khoá. Tắt hẳn: `web off`. Khoá bản web tách riêng với khoá của app.

## Slack ngay trong bản web

Bấm *Nối Slack* trong mục Slack của bản web, đăng nhập trong cửa sổ hiện ra. Từ đó trang web là một Slack đủ dùng: mọi chat riêng, kênh, thread, ảnh, file, emoji, tìm tin, sửa và xoá tin của mình. Tin tới ngay, gửi thẳng đúng chat hay thread, không mở cửa sổ và không gõ phím trên máy, kể cả khi máy đang khoá màn hình.

- Bên cạnh mỗi tin có nút 🤖: giao tin đó cho trợ lý, kèm lời dặn, hoặc giao 100%.
- Tin gửi bằng tên bạn có nhãn cho biết ai viết: *AI trả lời* (trợ lý tự viết, tự gửi), *AI soạn, bạn duyệt*, *Bạn viết*. *Gửi qua trợ lý* là tin từ bản cũ, lúc chưa ghi ai viết. Người khác trong Slack không thấy nhãn này.
- Phiên đăng nhập chỉ nằm trong Windows Credential Manager của máy này, không vào database, log, điện thoại hay trang web. Gỡ: bấm *Thôi nối* hoặc chạy `deskdive-assistant.exe slack off`.
- **Đây không phải cách Slack chính thức hỗ trợ.** Nó dùng phiên đăng nhập của bạn như trình duyệt, và tự xưng tên là DeskDive-Assistant. Quản trị Slack của công ty có thể thấy phiên này. Slack có thể đổi hoặc chặn bất cứ lúc nào. Hỏi quy định công ty trước khi nối.
- Không nối thì mọi thứ chạy như cũ: đọc thông báo Windows và gõ phím vào Slack.

## Tự trả lời

- Bật bằng nút ngay trên ô nhắn: *Tự trả lời* cho một người, *Tự trả lời mọi chat riêng*, hoặc từng thread trong kênh. Bật thread nào thì chỉ thread đó được trả lời.
- Câu hỏi phải đọc code mới biết: trợ lý nhắn một câu nhận tin, mở phiên Claude trong đúng repo để hỏi, rồi gửi câu trả lời. Phiên này **chỉ đọc file**, không chạy lệnh, không sửa. Cần xem DB, log hay sửa code thì nó chuyển cho bạn quyết.
- Người ta "ok", "cảm ơn" thì cuộc trò chuyện tự kết thúc. Việc đã trả lời xong mà `idle_end_minutes` phút (mặc định 60) không ai nhắn thêm cũng tự kết thúc. Việc còn chờ bạn thì không tự đóng.
- Bạn kết thúc việc bất cứ lúc nào, kể cả đang chạy: bấm *Kết thúc việc* hoặc nhắn "kết thúc", "xong", "dừng". Mọi chương trình mà lượt đó mở ra cũng dừng theo; còn lượt chạy xong bình thường thì những gì nó cố ý để chạy tiếp (server thử, app) vẫn chạy. Phần code sửa dở còn nguyên ở nhánh riêng.
- Người ta nhờ làm việc, báo bug: câu tự trả lời chỉ là nhận tin ("dạ để em xem rồi báo lại"), không nhận lời, không hứa, không chốt cách làm thay bạn. Kế hoạch gửi cho bạn duyệt trước.
- Người này nói "để Mai trả lời em" thì trợ lý đọc cùng lúc hai chat riêng có nhắc tên nhau, nên hiểu được câu trả lời của người kia.
- Ô soạn tin trong Slack đang có chữ hay file bạn để dở thì trợ lý **xoá luôn** rồi gửi câu của nó, không giữ lại. Nó chờ bạn ngừng gõ 3 giây mới làm.
- Câu tự trả lời mà không gửi được (máy khoá, có người đang dùng máy) thì **không** tự gửi lại: nó báo bạn và để câu soạn sẵn ở việc đó.

## Khi bạn không ngồi máy

- Đúng một câu dài gửi tới đúng một chỗ hai lần trong 10 phút thì trợ lý không gửi lần thứ hai, và báo bạn.
- **Máy tính khoá màn hình thì không gõ được vào Slack.** Tin bạn đã viết hoặc đã duyệt được giữ lại, báo bạn ngay, và tự gửi khi máy mở khoá, chờ tối đa 4 giờ. Muốn thôi thì nhắn "huỷ gửi". Câu trả lời đã đổi so với lúc duyệt thì không gửi, bạn duyệt lại. Đã bắt đầu gõ thì không huỷ kịp nữa.
- Trợ lý báo câu nào **"CÓ THỂ đã gửi"** thì bạn xem Slack trước: nó đã bấm gửi, hoặc bị tắt đúng lúc đang gõ, mà không kiểm tra được. Nó không tự gửi lại câu đó.
- Lệnh từ điện thoại tới trễ hơn 10 phút (máy tắt, mất mạng): gửi tin, duyệt, push và bật tự động thì trợ lý hỏi lại chứ không làm. Kết thúc việc, tắt tự động và lời dặn vẫn có hiệu lực. Trễ hơn 12 giờ thì bỏ hết và báo bạn.
- Muốn dùng từ xa cả ngày thì đặt Windows không tự ngủ (và không tự khoá, nếu chỗ bạn ngồi an toàn). Trợ lý chỉ giữ máy thức trong lúc có việc đang chạy.
- Claude hết lượt dùng: trợ lý báo một lần rồi tự phân tích lại tin đang chờ mỗi giờ. Việc sửa code hay phiên Claude bị ngắt vì hết lượt thì bạn nhắn "làm lại". Claude bị đăng xuất: nó nói rõ, cần đăng nhập lại trên máy.
- Slack trên máy bị tắt quá 10 phút, hoặc Windows không cho đọc thông báo nữa: trợ lý báo bạn, vì lúc đó tin mới không tới được.
- Trợ lý bị tắt giữa chừng: chạy lại thì tin chưa gửi sang điện thoại vẫn còn, tin chưa phân tích được xem tiếp, lời bạn dặn thêm vẫn được làm, còn việc đang làm dở thì hỏi bạn chứ không tự làm lại.
- Claude nói xong nhưng có thao tác bị chặn thì trợ lý báo "có thể CHƯA xong" và không tự gửi câu trả lời cho người ta.

## Cái gì tự làm, cái gì luôn hỏi

| Việc | Mặc định | Khi bật tự động |
|---|---|---|
| Trả lời chat riêng | Hỏi | Tự gửi bằng tên bạn |
| Sửa code trên nhánh riêng | Hỏi | Tự sửa, chưa chạy test và hook của repo |
| Trả lời trong thread | Hỏi | Tự gửi vào thread bạn đã bật |
| Push nhánh | Hỏi | **Vẫn hỏi** |
| Điều khiển màn hình | Hỏi, chỉ khi bạn tự nhờ | **Vẫn hỏi** |

Tự trả lời bỏ qua, để bạn tự quyết: mật khẩu, tiền lương, nhân sự, xin duyệt, xin quyền, dữ liệu khách, khi người ta hỏi có phải bot không, câu có chỗ giống mật khẩu hay chuỗi kết nối, câu bắt đầu bằng "/" (Slack coi là lệnh), và khi nó không chắc.
Tối đa 100 câu mỗi người hoặc mỗi thread mỗi ngày (`max_auto_per_chat`). AI vẫn có thể trả lời sai, nên bật cho vài người trước.

Riêng câu hỏi về code, logic, cách một màn hình chạy: đặt `answer_questions = true` trong `config.toml` thì trợ lý đọc code rồi trả lời luôn trong mọi chat riêng, kể cả chat đang tắt tự trả lời. Tin có nhờ làm, nhờ sửa, chốt yêu cầu hay hẹn giờ vẫn chờ bạn. Nhóm và thread không áp dụng.

**Bước cần bạn cho phép.** Khi điều khiển màn hình, các bước dễ gây hậu quả (Enter, Backspace, Delete, Ctrl+W, Alt+F4, chữ có xuống dòng) luôn dừng lại chờ. Điện thoại hiện thẻ *Cần bạn cho phép*, ghi rõ phím gì, ở cửa sổ nào, với hai nút *Cho phép* và *Không cho phép*; bấm được ngay trên thông báo nếu đọc được hết nội dung ở đó. Mỗi bước một thẻ, chờ 5 phút, không trả lời thì không làm. Ngồi ở máy thì vẫn bấm Confirm trên màn hình như cũ. Claude không tự trả lời thay bạn được. Nếu bạn tự chạy `deskdive daemon` thì chỉ xác nhận được tại máy.

## Giới hạn

- Chỉ thấy tin mà Slack hiện thành thông báo Windows. Tin có thể bị cắt ngắn, không có ảnh, không có lịch sử cũ, và không thấy tin bạn tự gõ trong Slack.
- Trong kênh chỉ trả lời được vào thread của tin đã báo tới máy (`try-thread <số việc>` để gõ thử, không gửi). Nhắn tự do chỉ dùng cho chat riêng. Group chat chỉ xem.
- Gửi tin chiếm bàn phím vài giây, chờ bạn ngừng gõ tối đa 3 phút, và cần máy không khoá. Clipboard dạng chữ được trả lại; ảnh hoặc file đang chép sẽ mất.
- Địa chỉ đường hầm đổi mỗi khi trợ lý khởi động lại. Điện thoại tự nhận địa chỉ mới qua ntfy.sh, thường vài giây. Đường hầm miễn phí của Cloudflare không cam kết luôn chạy; đứt thì điện thoại tự chuyển sang ntfy.sh, có lại thì tự quay về.
- Tin quan trọng mà 20 giây điện thoại chưa lấy thì gửi thêm một bản qua ntfy.sh. Bản trùng không hiện hai lần.
- Phần dự phòng ntfy.sh miễn phí 250 tin trong 24 giờ cho mỗi địa chỉ mạng, tính cả hai chiều nếu điện thoại chung Wi-Fi, và giữ tin 12 giờ. Trợ lý tự đếm: còn 40 tin thì thôi gửi từng bước, chỉ gửi tin Slack, câu cần bạn quyết và kết quả. Hết hẳn thì tin nằm chờ ở máy tính, đúng thứ tự, 15 phút thử lại một lần. Con số chỉ là ước lượng, vì thiết bị khác cùng mạng dùng ntfy thì trợ lý không thấy.
- Tin giữ trên máy 40 giờ cho điện thoại lấy. Tắt điện thoại lâu hơn thì dùng lệnh `/tải lại`.
- Cùng một người (hoặc cùng một thread) nhắn tiếp trong 6 tiếng thì AI đọc nội dung rồi quyết: nói tiếp chuyện cũ thì vẫn là một việc, kể cả khi bạn đã trả lời câu trước hoặc đã gửi kết quả cho họ; chuyện khác thì tách việc mới và việc cũ giữ nguyên. Quá 6 tiếng thì là việc mới. Trong khung chat với trợ lý cũng vậy, không giới hạn giờ: tin nói tiếp một việc bạn đã giao và chưa xong thì được chuyển vào việc đó, trợ lý báo "Tôi hiểu đây là nói tiếp việc #N". Lỡ bị tách làm hai thì gộp bằng `deskdive-assistant join <số việc bỏ> <số việc giữ>`. Ngoại lệ, thành việc mới: bạn đã tự bấm *Kết thúc việc*, việc trước đang chạy hoặc đang chờ bạn duyệt để làm, hoặc còn code chưa push.
- Mỗi việc chỉ hiện một chỗ. Phiên Claude mà trợ lý tự mở để đọc code hay làm việc đó không nằm trong mục Phiên Claude; các bước nó làm hiện ngay trong thẻ việc. Người ta nhắn dồn dập thì vẫn dùng lại một phiên.
- Trong kênh, mỗi tin nhắn thẳng vào kênh cũng được so nội dung với các việc đang mở của kênh đó: cùng một chuyện thì nhập vào một việc, kể cả của nhiều người. Tin chỉ để biết thì được ghi vào việc đó mà không hỏi lại. Thread bạn đã bật tự trả lời thì để riêng.
- Phiên Claude làm việc cho một thẻ mà gặp lệnh cần duyệt quyền (repo tự quy định, ví dụ ghi Jira, `git push`) thì thẻ hiện đúng lệnh đó với nút Cho phép / Không cho phép. Mỗi lần bấm chỉ cho đúng một lệnh; 1 tiếng không trả lời thì không chạy. Phiên bạn nhắn thẳng ở mục Phiên Claude chưa có nút này.
- Trợ lý chờ 3 đến 10 giây xem người ta nhắn thêm không rồi mới phân tích (`debounce_secs` là mức lâu nhất). Tin gốc thì sang điện thoại ngay, không chờ.
- Phiên Claude đang mở trong VS Code: prompt từ điện thoại chạy trên bản nối tiếp có cùng ngữ cảnh, không hiện trong tab VS Code đó.

## An toàn

- Mã QR là chìa khoá điều khiển máy tính, gồm cả prompt Claude ở mọi thư mục. Đừng chụp hay gửi cho ai. Nên đặt khoá màn hình cho điện thoại.
- Phiên Claude từ điện thoại dùng chế độ `session_mode` trong `config.toml`. Mặc định `auto`: Claude tự xét từng lệnh vì không có ai bấm cho phép.
- Tin của người khác tự nó chỉ dẫn tới Claude có công cụ **đọc file**, hoặc sửa file ở nhánh riêng nếu bạn duyệt hay đã bật tự sửa: không có terminal, không đọc các file thường chứa mật khẩu và khoá (`.env`, `appsettings*.json`, `docker-compose*`, `*.pem`...). Nhưng khi **bạn** giao việc của họ cho một phiên Claude thì phiên đó có đủ công cụ, kể cả terminal, và đọc cả tin của họ. Đọc lại trước khi giao.
- Tin của họ không đổi được trạng thái, ghi nhớ, lời nhắc hay quyền điều khiển máy. Trợ lý chỉ lưu những điều này khi thấy đúng chữ bạn đã gõ.
- Phiên trả lời người khác tách khỏi phiên của bạn. Bạn nhắn vào phiên nào thì phiên đó thôi trả lời họ.
- Phần gửi Slack tự gõ phím, không qua DeskDive, vì DeskDive bắt xác nhận từng phím Enter.
- Tin nhắn và code liên quan được gửi tới Claude; điều khiển máy thì gửi cả ảnh màn hình. Lịch sử lưu trên máy, không mã hoá.
- Máy chủ chỉ nghe trong chính máy này (127.0.0.1); đường hầm là cửa duy nhất và chỉ nối đi ra. Không biết phần địa chỉ bí mật thì chỉ nhận được lỗi 404; biết cũng chỉ thấy chữ đã mã hoá, và không gửi lệnh vào được vì thiếu khoá.
- Cloudflare thấy: có thiết bị nào đó nối tới, lúc nào, cỡ tin bao nhiêu. Không thấy nội dung.
- Tự trả lời người khác chỉ được nói bạn bận giờ nào, không nói bận việc gì.

Rủi ro còn lại, bạn nên biết:

- Tự trả lời có thể nói ra nội dung code cho bất kỳ ai trong thread đó, kể cả khách ngoài công ty. Chỉ bật ở nơi ai cũng được xem code.
- Tên hiển thị trong Slack không phải là duy nhất. Hai người trùng tên thì trợ lý không phân biệt được.
- Chương trình khác chạy cùng tài khoản Windows đọc được khoá và lịch sử.
- Push chạy hook `pre-push` của repo, tức là chạy code trong nhánh đó. Xem code trước khi push.
- App hoặc đồng hồ được quyền đọc thông báo trên điện thoại bấm được các nút trên thông báo (duyệt, gửi).

## Build lại

- Lần đầu: chép `config.example.toml` thành `config.toml` rồi sửa, hoặc chạy `setup`.
- Máy tính: `stop`, rồi `cargo build --release`.
- Cập nhật app không cần gửi file: chép APK đã ký vào `%LOCALAPPDATA%\deskdive-assistant\app\` với tên `DeskDive-<bản>.apk`, ví dụ `DeskDive-0.7.1.apk`, và tăng cả `versionCode`. App từ bản 0.7.0 tự tải bản cao nhất ở đó rồi cài khi bạn không mở app. Android có thể hỏi một lần cho phép DeskDive cài ứng dụng; Android 11 trở xuống thì hỏi mỗi lần. Bản mới của trợ lý hay bản web không cần APK.
- APK: `cd android`, `.\gradlew assembleRelease`. Khoá ký ở `%LOCALAPPDATA%\deskdive-assistant\phone.jks`, mật khẩu trong `android\keystore.properties`. Mất khoá thì phải gỡ app cũ mới cài được bản mới.

## Nguồn

Cách nói chuyện với Slack học từ [slaq](https://github.com/DangerBlack/slaq) (MIT, Daniele Baschieri). Tên emoji lấy từ [emoji-data](https://github.com/iamcal/emoji-data) (MIT, Cal Henderson). Giấy phép đầy đủ ở `THIRD_PARTY_LICENSES` của thư mục gốc.

## Giao 100%

Bật cho mọi việc (tab Việc), cho một việc (nút trên thẻ), hoặc cho một chat Slack: mở chat trong bản web, bấm 🤖 Trợ lý, bật "Giao 100% việc mới từ đây". Trong kênh thì chỉ nhận việc có nhắc tên bạn.

- Chưa rõ thì trợ lý nhắn hỏi đúng người, rồi tắt hẳn phiên. Có tin mới thì đối chiếu với từng câu đã hỏi: rõ hết thì chạy lại và làm tiếp, chưa rõ thì hỏi lại đúng chỗ đó (tối đa 5 lần, rồi báo bạn).
- Sau `nudge_hours` giờ (mặc định 4) mà chưa ai trả lời thì nhắc lại trong giờ làm việc, tối đa 3 lần, mỗi ngày một lần.
- Lệnh cần quyền thì một lượt Claude riêng, không có công cụ nào, đọc lệnh rồi quyết. Lệnh nào được tự cho phép đều ghi trong nhật ký của việc.
- Luôn hỏi bạn: merge PR, deploy, ghi database, push lên nhánh chung, ghi đè hoặc xoá thứ khó lấy lại, file chứa mật khẩu, đổi cài đặt máy, gõ chữ trên màn hình.
