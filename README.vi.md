# SLClean

App dọn ổ đĩa Windows cho người vừa viết code, vừa chơi game, vừa chạy công cụ AI trên cùng một ổ chật.

[English](README.md) · [Tải về](https://github.com/SalyyS1/SLClean/releases) · [Dòng lệnh và CI](docs/cli-and-ci.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/clean-vi-dark.png">
  <img src="docs/img/clean-vi-light.png" alt="Màn hình Dọn dẹp, với dữ liệu mẫu">
</picture>

Mở lên là app tự quét. Bạn thấy một con số, là phần dọn được ngay mà không mất gì, và một nút. Muốn xem kỹ thì mọi thứ được liệt kê bên dưới.

App không xoá gì khi bạn chưa xác nhận. Không quảng cáo, không gửi dữ liệu đi đâu; kết nối mạng duy nhất là kiểm tra phiên bản mới, và bạn tắt được.

## Cài đặt

Lấy `SLClean_<phiên bản>_x64-setup.exe` hoặc bản một file `SLClean-portable.exe` ở [Releases](https://github.com/SalyyS1/SLClean/releases). Cả hai đều không cần quyền quản trị.

File chưa được ký số nên lần đầu mở SmartScreen sẽ cảnh báo. Đối chiếu với `SHA256SUMS.txt` rồi chọn **More info → Run anyway**.

## Dọn những gì

Các mục được chia theo việc gì xảy ra khi xoá chúng:

| | Ví dụ | Tick sẵn |
|---|---|---|
| **Dọn thoải mái** | cache trình duyệt và app, npm, pip, uv, gói Windows Update đã tải, bản Claude Code cũ, bộ cài mà trình cập nhật để lại | có |
| **Phải tải hoặc build lại** | `target`, `node_modules`, cache Gradle và Maven, thư viện Minecraft | không |
| **Xem trước khi dọn** | bản ghi phiên AI, lịch sử file của trình soạn thảo, `D:\tmp`, `Windows.old`, Thùng rác | không bao giờ |

Thư mục build được tìm trên mọi ổ cố định, kể cả chỗ Antigravity, Codex và Claude Code đặt dự án nháp.

## Vì sao con số thấp hơn app khác

SLClean tính đúng phần ổ đĩa sẽ trống thêm:

- Cộng chỗ file thật sự chiếm trên đĩa, không cộng độ dài file. File nén, file thưa và file chỉ nằm trên đám mây chiếm ít hơn con số chúng ghi.
- uv, pnpm và Bun dùng chung file gói với dự án của bạn qua hardlink. Xoá cache không lấy lại được phần đó, nên app cho xem nhưng không tính vào.
- Thư mục nằm trong một thư mục khác cũng có trong danh sách chỉ được tính một lần.
- Trong thư mục tạm, file của 24 giờ qua được giữ lại, thư mục đang có chương trình chạy bên trong cũng vậy. Dung lượng hiện ra đã trừ sẵn.

Lúc dọn app theo đúng các quy tắc này, xong thì báo từng ổ trống thêm bao nhiêu. Đưa vào Thùng rác thì ổ chưa trống thêm cho tới khi đổ, và app nói rõ điều đó.

## Các màn hình khác

- **Dung lượng**: thư mục theo kích thước, file trên 100 MB, file giống hệt nhau. Khi chạy với quyền quản trị, app đọc thẳng bảng file NTFS nên nhanh hơn và thấy cả thư mục bị chặn. File trùng luôn còn ít nhất một bản.
- **Ứng dụng**: gỡ một hoặc nhiều app, tìm thư mục app đã gỡ để lại, cập nhật qua winget.
- **Công cụ**: mục khởi động, bộ nhớ, tinh chỉnh Windows bật tắt được, app nào đang giữ file, và các phiên AI.
- **Nhật ký**: các lần dọn, thứ gì phình ra giữa hai lần quét, báo cáo HTML và CSV.

## Những thứ không bao giờ đụng tới

Gốc ổ đĩa, bản thân Windows, runtime trong `Program Files`, thư mục home cùng các thư mục con chuẩn, `.ssh`, `.gnupg`, ổ ảo của WSL và Docker đều bị từ chối ngay trong bộ dọn, dù giao diện yêu cầu gì. Junction và symlink chỉ bị gỡ liên kết, không bao giờ đi theo vào trong.

Thư mục bạn thêm ở **Cài đặt → Thư mục không đụng tới** sẽ không bị quét, cũng không bị dọn.

## Giới hạn

- "Mở lần cuối" lấy từ những gì Explorer, Start menu và thanh tác vụ ghi lại. Công cụ chỉ chạy từ terminal có thể trông như chưa dùng.
- Thư mục còn sót được đối chiếu theo tên với app đã cài. Hãy xem lại những cái lạ trước khi xoá.
- Windows 10 và 11, x64.

## Tự build

Cần Rust, Visual Studio C++ build tools và Node.js 22.

```bat
npm install
npm run dev
npm run build
```

Kiểm tra:

```bat
npm run test:rust
npm run check:strings
npm run verify:ui
```

`verify:ui` mở giao diện trong Chrome ẩn với dữ liệu mẫu và đi qua mọi màn hình. Giao diện là HTML, CSS và module JavaScript thuần trong `ui/`; phần quét và dọn viết bằng Rust trong `src-tauri/src/`. Muốn thêm chỗ cần dọn, bắt đầu từ `catalog_specs.rs`.

## Giấy phép

[MIT](LICENSE)
