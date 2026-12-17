# Ferox Browser

Trình duyệt web viết bằng **Rust** trên Windows, sử dụng nhân **Chromium (Edge WebView2)**, tích hợp **AdBlock (`adblock-rust` — lõi của Brave)** ngay tầng mạng, hỗ trợ **Chrome/Edge Extensions (Manifest V3)** và tối ưu RAM bằng cơ chế **Ngủ đông tab (Tab Sleeping)**.

## Tính năng chính

- **Nhân Chromium chuẩn (Edge WebView2):** Tương thích đầy đủ HTML5/CSS3/JS, YouTube, web app hiện đại và DevTools (`F12`).
- **AdBlock tích hợp (`adblock-rust`):**
  - Chặn quảng cáo & tracker ở tầng mạng (`WebResourceRequested`) trước khi tải script/ảnh/iframe.
  - Ẩn khung quảng cáo trống bằng bộ lọc thẩm mỹ CSS (`DOMContentLoaded`).
  - Tự động tải và cập nhật **EasyList**, **EasyPrivacy**, **Peter Lowe's List**, **uBlock Origin Quick Fixes** kèm bộ lọc offline tích hợp sẵn.
  - **YouTube AdBlock chuyên biệt:** cắt bỏ `adPlacements`/`playerAds`/`adSlots` và quảng cáo feed ngay trong dữ liệu trang trước khi render, bỏ qua popup chống AdBlock, đồng thời tự tắt tiếng & tua nhanh nếu gặp quảng cáo chèn luồng (SSAI).
  - Quản lý whitelist theo tên miền, quy tắc tùy chỉnh (cú pháp Adblock Plus) và nhật ký chặn tại `ferox://adblock`.
- **Hỗ trợ Chrome / Edge Extensions (Manifest V3):**
  - Bật `AreBrowserExtensionsEnabled` ở tầng WebView2 Profile.
  - Nạp **thư mục Unpacked** hoặc gói **`.zip` / `.crx`** tại `ferox://extensions` hoặc nút 🧩 trên thanh công cụ.
  - Hiển thị icon extension đã ghim trên thanh công cụ và mở popup giao diện thật (`chrome-extension://<id>/<default_popup>`).
  - Đi kèm extension mẫu để thử ngay: `sample-extensions\dark-boost` (bật/tắt chế độ nền tối cho mọi trang web).
- **Quản lý Tab, Workspaces & Split View (kiểu Zen):**
  - **Workspaces:** Phân tách tab theo từng không gian làm việc (tùy biến tên, icon, màu sắc), thanh chuyển nhanh ở đáy sidebar hoặc `Ctrl+Alt+Left/Right` & `Ctrl+1..9`.
  - **Split View:** Chia đôi 2 tab song song (`Ctrl+Shift+S`, nút Split trên thanh công cụ, hoặc chuột phải lên tab) với thanh kéo điều chỉnh tỷ lệ và double-click để cân bằng 50/50.
  - **Command Palette (`Ctrl+K` / `Ctrl+Shift+P`):** Tìm kiếm nhanh và nhảy thẳng sang tab đang mở ở mọi workspace, chuyển workspace, chạy lệnh trình duyệt hoặc mở dấu trang.
  - **Tự động ẩn thanh địa chỉ & thanh dấu trang:** Mặc định ẩn gọn để tối đa diện tích trang web; rê chuột lên mép trên (`5px`) hoặc bấm `Ctrl+L` / `Ctrl+F` để trượt mượt xuống, bấm nút ghim hoặc `Ctrl+Alt+T` để cố định.
  - **Media Controls chuẩn Zen & Video Miniplayer không viền (`Alt+P` / `Ctrl+Shift+M`):** Bộ điều khiển gọn đặt ngay ở đáy thanh tab bên trái (`#zenMediaBar`) gồm Play/Pause, Trước/Tiếp, Âm lượng (kéo hoặc lăn chuột) và **tự mở rộng thanh tua thời gian** khi rê chuột vào; khi tách video ra **Miniplayer (`Alt+P`)**, cửa sổ bỏ thanh tiêu đề trên để hiển thị **100% video tràn viền** bo góc, luôn nổi trên cùng (`Always-on-Top`), nhấn giữ kéo di chuyển từ bất kỳ vị trí nào trên Miniplayer, resize tự do 8 hướng và chỉ hiện HUD điều khiển/timeline khi rê chuột vào — trong khi phần còn lại của trang gốc vẫn hiển thị và tương tác bình thường (chỉ vùng phát video được thay bằng khung chờ Miniplayer kèm nút đưa về tab).
  - Kéo thả sắp xếp tab, ghim tab, nhân đôi tab, tắt/bật tiếng tab, mở lại tab vừa đóng (`Ctrl+Shift+T`), **InPrivate (`Ctrl+Shift+N`)**, và **Tab Sleeping** tiết kiệm RAM.
- **Tích hợp Windows & Quyền riêng tư:**
  - **Single-Instance & Default Browser:** Mở liên kết từ ứng dụng ngoài (Discord, Zalo, Telegram...) hoặc tệp HTML/PDF cục bộ bay thẳng vào tab mới của cửa sổ đang chạy; đăng ký làm trình duyệt mặc định Windows ngay trong `ferox://settings`.
  - **Site Info & Permissions:** Bấm biểu tượng bảo mật ở đầu thanh địa chỉ để cấu hình quyền Camera, Micrô, Vị trí, Thông báo, Bảng nhớ tạm theo từng trang hoặc xóa cookie riêng của trang đó.
  - **Chuyển dữ liệu từ trình duyệt khác (tự phát hiện & có xin quyền):** Tự động quét Windows Registry (`StartMenuInternet`) kết hợp AppData để phát hiện trình duyệt đã cài và từng hồ sơ (**Zen Browser, Firefox, Cốc Cốc, Edge, Brave, Chrome, Comet nhiều profile, Vivaldi, Opera, Arc...**), tự định vị tệp `Bookmarks`, `History`, `places.sqlite`, hiển thị trước đường dẫn/dung lượng và luôn mở **hộp thoại cấp quyền** (xác thực cả ở UI lẫn backend) trước khi đọc bản sao tạm thời; hỗ trợ tại `ferox://settings`, `ferox://bookmarks`, `ferox://history`, cùng nhập/xuất Netscape Bookmarks HTML và xóa lịch sử/cookie/cache/site data.
- **Đầy đủ tiện ích trình duyệt:**
  - Lưu trữ cục bộ bằng **SQLite** (`%LOCALAPPDATA%\Ferox\FeroxBrowser\data\ferox.db`): Lịch sử, Dấu trang, Thanh dấu trang (`Ctrl+Shift+B`), Quản lý tải xuống (Tạm dừng/Tiếp tục/Hủy/Mở thư mục), Phiên làm việc.
  - Tìm trong trang (`Ctrl+F`), Thu phóng (`Ctrl++` / `Ctrl+-` / `Ctrl+0`), Toàn màn hình (`F11` & video HTML5), In trang (`Ctrl+P`).
  - Hỗ trợ Tiếng Việt (mặc định) và English, giao diện Tối/Sáng.

## Tải bản phát hành (Releases)

Tải cho Windows 10/11 (x64) tại [GitHub Releases](https://github.com/bbnahihi/ferox-browser/releases/latest):
- **Bộ cài đặt Windows (Khuyên dùng):** `FeroxBrowser-Setup-1.0.0-windows-x64.exe` (tự tạo lối tắt Start Menu/Desktop, đăng ký Windows Default Apps và hỗ trợ gỡ cài đặt chuẩn).
- **Bản chạy ngay (Portable):** `ferox-browser-v1.0.0-windows-x64.exe` hoặc `ferox-browser-v1.0.0-windows-x64.zip` (kèm extension mẫu), cùng tệp kiểm tra `SHA256SUMS.txt`.

## Cách build và chạy

Yêu cầu: Windows 10/11 (đã có sẵn Edge WebView2 Runtime) và Rust toolchain (`x86_64-pc-windows-msvc`).

```powershell
# Chạy unit tests
cargo test

# Build bản tối ưu (Release)
cargo build --release

# Khởi chạy trình duyệt
.\target\release\ferox-browser.exe

# (Tùy chọn) Đóng gói bộ cài đặt Windows bằng Inno Setup 6
iscc installer\ferox-browser.iss
```

## Thử nhanh Extension mẫu

1. Mở Ferox Browser, nhấn biểu tượng 🧩 trên thanh công cụ (hoặc mở `ferox://extensions`).
2. Nhấn **Nạp thư mục Unpacked** và chọn thư mục `sample-extensions\dark-boost`.
3. Nhấn icon **Dark Boost** trên thanh công cụ để bật/tắt nền tối trên bất kỳ trang web nào.

## Phím tắt

| Phím tắt | Chức năng |
| :--- | :--- |
| `Ctrl+T` | Mở tab mới |
| `Ctrl+W` | Đóng tab hiện tại |
| `Ctrl+Shift+T` | Mở lại tab vừa đóng |
| `Ctrl+Shift+N` | Mở tab riêng tư (InPrivate) |
| `Ctrl+K` / `Ctrl+Shift+P` | Mở Bảng lệnh nhanh (Command Palette) |
| `Ctrl+Shift+S` | Bật / tắt Chia đôi màn hình (Split View) |
| `Ctrl+Alt+S` | Ẩn / hiện thanh tab bên |
| `Ctrl+Alt+T` | Ghim / tự động ẩn thanh địa chỉ & thanh dấu trang |
| `Ctrl+Shift+M` | Mở bảng Điều khiển Media toàn trình duyệt |
| `Alt+P` | Bật / tắt Video Miniplayer nổi trên cùng |
| `Ctrl+Alt+Left` / `Ctrl+Alt+Right` | Chuyển Workspace trước / tiếp theo |
| `Ctrl+1` .. `Ctrl+9` | Nhảy nhanh tới tab thứ 1–9 (hoặc tab cuối) |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Chuyển tab tiếp theo / trước đó |
| `Ctrl+L` | Chọn thanh địa chỉ |
| `Ctrl+F` | Tìm kiếm trong trang |
| `Ctrl+D` | Lưu / xóa dấu trang hiện tại |
| `Ctrl+Shift+B` | Ẩn / hiện thanh dấu trang |
| `Ctrl+H` / `Ctrl+J` | Mở Lịch sử / Tải xuống |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Phóng to / Thu nhỏ / Đặt lại 100% |
| `F5` / `Ctrl+R` | Tải lại trang |
| `F11` | Toàn màn hình |
| `F12` / `Ctrl+Shift+I` | Mở DevTools |
| `Alt+Left` / `Alt+Right` | Quay lại / Tiến tới |
| `Esc` | Đóng popup / thanh tìm kiếm / thoát toàn màn hình |
