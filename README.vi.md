# Rust Minimal Editor

[English](README.md) · **Tiếng Việt**

**Trình soạn thảo code nhỏ gọn cho Linux. Mở lên là gõ: không có chế độ phải nhớ, không phải cài plugin.**

![Sửa mã Rust với cây thư mục đang mở](assets/editor.png)

## Vì sao nên dùng

- **Mở lên là đủ dùng.** Có sẵn tab, chia vùng soạn thảo, nhiều con trỏ, mở nhanh file và tìm trong cả thư mục.
- **Hiểu code của bạn.** Gợi ý, báo lỗi, sửa nhanh và nhảy tới khai báo cho Rust, TypeScript, JavaScript và PHP, dùng language server có trên máy bạn.
- **Cẩn thận với file.** Lưu lỗi giữa chừng thì file cũ còn nguyên, có báo khi chương trình khác đã đổi file, và mở lại app vẫn hoàn tác tiếp được.
- **Đổi được theo ý bạn.** Gán lại được hầu hết phím tắt, cài đặt là file văn bản thường.
- **Một file chạy khoảng 14 MB**, viết bằng Rust và [egui](https://github.com/emilk/egui), không nhúng trình duyệt.

| Mở nhanh file | Chia vùng soạn thảo |
| --- | --- |
| ![Tìm file bằng một phần của tên](assets/quick-open.png) | ![Hai file cạnh nhau](assets/split.png) |

## Cài đặt

Hiện chỉ có Linux. macOS và Windows nằm trong kế hoạch, chưa dùng được.

### Tải về

Cần máy Intel hoặc AMD 64-bit, X11 hoặc XWayland, và glibc 2.35 trở lên, ví dụ Ubuntu 22.04, Debian 12 hoặc Fedora 36.

1. Lấy file `.tar.gz` ở trang [Releases](https://github.com/YiSuSNHH/rust-minimal-editor/releases).
2. Giải nén rồi chạy trình cài:

```sh
tar xzf rust-minimal-editor-*-x86_64-linux.tar.gz
cd rust-minimal-editor-*-x86_64-linux
./install.sh
```

App chỉ cài cho tài khoản của bạn, trong `~/.local`, và có thêm mục trong menu ứng dụng. Gỡ bằng `./uninstall.sh`. Muốn kiểm tra file tải về, tải thêm file `.sha256` rồi chạy `sha256sum -c *.sha256`.

### Build từ mã nguồn

Cần Rust 1.92 trở lên.

```sh
git clone https://github.com/YiSuSNHH/rust-minimal-editor
cd rust-minimal-editor
make install
```

### Chương trình tùy chọn

| Chương trình | Dùng để |
| --- | --- |
| `git` | Đánh dấu file đã đổi trong cây thư mục |
| `gio` | Chuyển file bị xóa vào thùng rác |
| `fc-list`, `fc-match` | Chọn font |
| `rust-analyzer`, `vtsls`, `phpactor` | Tính năng code cho Rust, TypeScript và JavaScript, PHP |

## Sử dụng

```sh
rust-minimal-editor             # mở lại chỗ đang làm dở
rust-minimal-editor .           # mở thư mục này
rust-minimal-editor ghi-chu.md  # mở hoặc tạo file
```

Giao diện là tiếng Việt khi máy bạn dùng tiếng Việt, còn lại là tiếng Anh. Đổi được trong cài đặt.

| Phím | Việc |
| --- | --- |
| `Ctrl+P` | Mở file theo tên |
| `Ctrl+Shift+F` | Tìm trong thư mục |
| `Ctrl+F`, `Ctrl+R` | Tìm, thay |
| `Alt+1` | Cây thư mục |
| `Alt+J` | Chọn thêm chỗ giống tiếp theo |
| `Ctrl+D`, `Ctrl+/` | Nhân đôi, bình luận |
| `F12` | Nhảy tới khai báo |
| `Ctrl+Space`, `Ctrl+.` | Gợi ý, sửa nhanh |
| `Ctrl+Shift+V` | Xem trước Markdown hoặc SVG |
| `Ctrl+,` | Cài đặt và toàn bộ phím tắt |

Kéo tab tới mép vùng văn bản để chia đôi. Language server chỉ chạy khi bạn bật cho từng thư mục ở thanh trạng thái, vì server có thể chạy code trong thư mục đó.

Muốn có icon cho file, chép thư mục của một bộ icon VS Code, ví dụ Material Icon Theme, vào `~/.config/rust-minimal-editor/extensions/` rồi mở lại app.

## Chưa có

Giao diện tối, tự xuống dòng, thay thế trong cả thư mục, đổi tên trong cây thư mục, và terminal bên trong app (`` Ctrl+` `` mở terminal của bạn).

## Trợ giúp và đóng góp

Báo lỗi ở [Issues](https://github.com/YiSuSNHH/rust-minimal-editor/issues), kèm tên bản Linux, kết quả của `rust-minimal-editor --version` và các bước gây lỗi.

Việc phát triển nằm ở một repo riêng, mỗi bản phát hành được chép sang đây. Pull request được nhận sẽ đưa vào repo đó và xuất hiện ở bản kế tiếp. `make test` và `make clippy` chạy mọi kiểm tra.

## Giấy phép

[MIT](LICENSE). Thư viện và font nằm trong app giữ giấy phép riêng, liệt kê ở [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt).
