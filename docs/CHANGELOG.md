# Có gì mới trong RSP

Mỗi phần là một bản. Phần trên cùng được ghi vào trang tải của bản kế tiếp và hiện trong app sau khi cập nhật.

## Bản tới

### Mới
- Ảnh và file gửi đi hiện ngay trong chat, không phải bấm vào mới thấy. Nhiều file đi chung một tin. Gửi lỗi thì tin vẫn nằm đó kèm nút "Gửi lại" và "Bỏ"; không bao giờ tự gửi lại.
- Video và ghi âm phát ngay trong chat. Thẻ PDF, Word, Excel, code có màu, loại file và vài dòng đầu nếu Slack có.
- Nhờ trợ lý "đọc group X" là nó đọc được: tự lấy tin mới nhất và các thread, cần thì lấy thêm tin cũ hoặc tìm chữ. Chỉ khi chính bạn nhờ. Câu trả lời cho người khác mà có đọc chat riêng thì đưa bạn xem trước.
- Nút "Tới tin chưa đọc" và "Tới tin mới nhất" có số đếm. Ctrl+K tìm được tên không dấu, tin chưa đọc lên đầu.
- Trong một việc, file đã sửa mở được bằng VS Code trên máy này.

### Nhanh hơn
- Tin nhắn và ảnh được lưu trên máy: mở app là thấy ngay, không phải chờ Slack. Ảnh và file giữ tối đa 500 MB, xoá được trong cài đặt; đăng xuất thì xoá hết.
- Các chat gần đây được tải sẵn nên bấm vào là hiện.
- Cuộn chat dài không còn nhảy, kể cả khi ảnh và tin cũ đang tải. Rời chat rồi quay lại vẫn đúng chỗ đang đọc.

### Thay đổi
- Trang Code ẩn đi. Muốn dùng lại: Cài đặt > Giao diện > Trang Code.

### Sửa lỗi
- Vạch "Mới" nằm sai chỗ, tên kênh đè lên nút khi cửa sổ hẹp.

## 0.10.8

### Mới
- Trang của một việc giống Claude Code trong VS Code: thấy từng bước agent làm (chạy lệnh nào, đọc gì, sửa file nào), bước đang chạy và đã chạy bao lâu.
- Thanh bên phải của việc: "Thay đổi" liệt kê file và xem khác biệt, "Phiên" cho biết ngữ cảnh đã dùng và hạn mức 5 giờ, 1 tuần.
- Trang Trợ lý có danh sách việc ở bên trái, bấm là mở.
- Xem file PowerPoint (.pptx) ngay trong Slack và trong phần code: chữ, bảng, ảnh, biểu đồ, ghi chú, tìm chữ. File xem được tới 50 MB.
- File gửi trong Slack được trợ lý tự lấy về cho agent đọc, không hỏi xin lại người gửi.

### Thay đổi
- Agent chỉ chạy test của phần vừa sửa và phần liên quan, trừ khi bạn hoặc quy tắc của repo bảo chạy hết. Nhóm nào chưa chạy thì ghi rõ.
- Một lượt làm được tới 3 tiếng (trước là 1 tiếng), để build và test dài không bị ngắt giữa chừng.

### Sửa lỗi
- App báo mất mạng dù mạng vẫn tốt: trợ lý bị treo khi một chat xin gợi ý trả lời hai lần cùng lúc. Đã sửa, và nếu có treo vì lý do khác thì trợ lý tự khởi động lại sau khoảng 2 phút.

## 0.10.7

### Mới
- Trợ lý không còn tự sửa code. Mọi việc sửa, tra logic hay kiểm tra đều giao cho agent mở ngay trong repo đó, dùng đúng skill, hướng dẫn và công cụ riêng của repo. Trợ lý chỉ phân việc, hỏi bạn và báo kết quả.
- Việc luôn mở đúng repo. Repo đang tắt thì hỏi bạn bật, không mở tạm ở repo khác. Agent thấy code nằm ở repo khác thì việc tự chuyển sang đó.
- Repo chưa có trên máy: gửi link và nhờ, trợ lý lấy về rồi hỏi bạn có bật và giao việc ở đó không.
- Nhiều việc trong cùng một repo chạy cùng lúc, mỗi việc trên nhánh riêng. Việc đang chờ bạn trả lời không giữ chỗ của việc khác.
- Mỗi việc ghi rõ thời gian: làm bao lâu, chờ bạn bao lâu, xếp hàng bao lâu.

### Nhanh hơn
- Bấm "Đồng ý" là agent bắt tay vào làm luôn, không phân tích lại từ đầu.
- Nhắn thêm vào việc đang có thì tin đi thẳng tới agent đang làm việc đó.

### Thay đổi
- Bỏ nút "Tự sửa code". Người khác nhờ sửa code thì trợ lý hỏi bạn trước, trừ khi bạn bật "Giao 100%".

### Sửa lỗi
- Qua chat khác, thread khác hay trang Trợ lý rồi quay về, vẫn đứng đúng chỗ đang đọc, không nhảy lên đầu nữa.

## 0.10.6

### Sửa lỗi
- Cập nhật xong không còn sót trợ lý bản cũ nằm lại trong máy.

## 0.10.5

### Mới
- Gõ @ khi nhắn trợ lý là hiện danh sách người trong Slack để chọn.

### Sửa lỗi
- Nhắn trợ lý mà không thấy trả lời: câu trả lời từng bị mất khi trợ lý ghi nhớ thêm một điều. Giờ luôn hiện, và hiện ngay trong chat nơi bạn hỏi.
- Nhờ trợ lý nhắn có @Tên là tag được người đó, viết hoa thường, thiếu dấu hay thiếu [ĐỘI] ở đầu cũng được. Không chắc là ai thì hỏi bạn trước khi gửi.
- Tắt và bật lại thông báo của một chat có tác dụng thật trên Slack. Không được thì app nói rõ.
- Ô tick chọn tin gửi kèm cho trợ lý hiện đúng, không còn viền và nền chồng lên nhau.
- Hai máy của bạn tự nối thẳng với nhau, không còn phụ thuộc Cloudflare.
- Tạm dừng thông báo thì trợ lý cũng im, và hết giờ là tự bật lại.
- Trang Trợ lý không còn nhảy lên trên khi có tin mới hoặc khi có việc đang chạy.
- Lúc mới mở, app vào Slack ngay khi nối xong, không còn đứng thêm tới nửa phút ở màn "Đăng nhập Slack".
- Trong lúc nối, app ghi "Đang nối với Slack…" thay vì báo chưa đăng nhập.

## 0.10.3

### Mới
- Icon Trợ lý mở một trang chat riêng, đặt được cạnh Slack.
- Bong bóng cho thấy trợ lý đang làm gì, vừa xong gì, việc nào chờ bạn.
- Nút Dừng ở mọi việc đang chạy. Phần đã làm giữ nguyên, nhắn tiếp là làm tiếp.
- Ô nhắn có hai tab "Slack" và "Trợ lý" (Ctrl+J).
- Mở nhiều chat cạnh nhau: Ctrl+bấm vào chat, kéo chat sang phải, hoặc Ctrl+\.
- Mở thêm cửa sổ RSP: Ctrl+Shift+N, hoặc "Mở cửa sổ riêng" ở menu của chat.

### Sửa lỗi
- Đang gõ thì tin nhắn không bị kéo lên nữa.
- Trợ lý nhắn Slack hoàn toàn không dùng chuột, bàn phím hay app Slack. Mất nối thì tin chờ rồi tự gửi.
- Trợ lý tìm được mọi nhóm bạn đang ở trong Slack, không gửi nhầm sang nhóm có tên gần giống.

## 0.10.2

### Mới
- Slack được làm lại giống app máy tính, nhanh hơn. Tự chọn mục nào hiện ở thanh trái.
- Bảng việc: nhiều việc chạy cùng lúc, tới 6 việc. Việc chờ người khác trả lời thì ngủ, có tin là làm tiếp.
- Mở Excel, Word, PDF, 3D, HTML, ảnh và video ngay trong app.
- Màn Code mới: lịch sử commit, ai viết dòng nào, so sánh hai bản, mở nhanh hơn.
- Gợi ý câu trả lời trong ô soạn tin, bấm Tab để dùng. Tóm tắt chat dài.
- Dạy kỹ năng cho trợ lý bằng hỏi đáp, hoặc mang skill của Claude Code vào. Trợ lý có sẵn cách làm cơ bản.
- Dùng được AI khác ngoài Claude: Codex, Antigravity, Gemini và dịch vụ dùng khoá API.
- Tự chọn hình, chỗ đứng, cỡ và màu của trợ lý trong Slack.
- Hai máy cùng tài khoản Slack tự nhận ra nhau, chọn một máy làm việc.
- Thêm repo bằng cách chọn thư mục.

### Sửa lỗi
- Ảnh, avatar và file trong Slack hiện đủ.
- Mở app là thấy Slack ngay, không còn chờ lâu ở màn đăng nhập.
- Cửa sổ Cài đặt rộng hơn, ảnh nền dễ nhìn hơn.

## 0.10.1

### Mới
- Slack ngay trong RSP, không cần mở Slack riêng: kênh, chat riêng, thread, ảnh, file và gọi nhóm (huddle) có micro và chia sẻ màn hình.
- Xem code ngay trong app: danh sách file đã đổi và phần khác nhau của từng file.
- Quyền theo từng người và từng repo: ai được nhờ trợ lý làm gì, ở repo nào.
- Kiến thức: ghi lại những điều trợ lý cần biết về công việc của bạn, nó dùng khi trả lời.
- Điều khiển máy này từ một máy khác.
- Tự chọn màu và ảnh nền cho app.
- Bong bóng trợ lý trên màn hình: bấm vào là hỏi được ngay, có số việc đang chờ. Bật trong menu ở icon cạnh đồng hồ.
- Chế độ trợ lý ngay trong một chat Slack.
- Xem có gì mới ở mỗi bản, ngay trong app.

### Sửa lỗi
- Đăng nhập Slack giờ là một bước riêng, xong là tự đóng.
