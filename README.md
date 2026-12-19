# Clipo

Clipo 是一个面向 macOS、Windows 和 Linux 的轻量剪贴板历史应用，使用 Rust 和 GPUI。目标是通过可配置的全局快捷键快速打开历史，用键盘搜索并重新粘贴。

当前项目提供原生窗口骨架。剪贴板监控、搜索、快捷键和持久化留待实现，存储方案待定。

## 本地运行

安装稳定版 Rust 和 [系统构建依赖](https://gpui.rs/docs/installation/#system-dependencies)，然后运行：

```sh
cargo run --locked
```

macOS 构建启用了 GPUI 的运行时着色器。Windows 使用 MSVC 工具链，Linux 同时启用了 Wayland 和 X11 后端。

界面使用 GPUI 原生组件。剪贴板历史的首屏计划展示有长度上限的纯文本预览，格式解析和持久化 I/O 放在后台，避免阻塞窗口唤起。
