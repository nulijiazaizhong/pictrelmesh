# Inno Setup Windows 安装包设计

## 意图

将 PictrelMesh Windows 安装包完全迁移到 Inno Setup，使本地构建和 GitHub Actions 生成同一种安装包实现。安装包继续服务于 Windows 10/11 x64 用户，并保留现有安装目录选择、开始菜单启动、卸载和个人配置处理能力。

## 目标

- 使用仓库内固定的 Inno Setup `.iss` 脚本生成 `PictrelMesh-<version>-Windows-x64-Setup.exe`。
- 保留 `PictrelMesh-<version>-Windows-x64.zip` 便携版产物。
- 安装到用户选择的目录，用户选择父目录时自动追加 `PictrelMesh`。
- 创建开始菜单启动和卸载快捷方式。
- 支持静默安装和静默卸载。
- 卸载默认保留 `%APPDATA%\PictrelMesh`，提供显式参数删除配置。
- GitHub Actions 安装固定版本的 Inno Setup，并通过同一个 PowerShell 脚本打包和测试。
- 发布流程只发布 Inno Setup 安装包和便携 ZIP。

## 非目标

- 继续生成或维护 MSI。
- 保留 Velopack 更新、生命周期钩子或 C# 引导程序。
- 实现应用自动更新。

## 约束

- Flutter Release 输出目录保持 `client/build/windows/x64/runner/Release/`。
- 版本号继续从 `client/pubspec.yaml` 读取，并检查生成的 `pictrelmesh.exe` 版本。
- 安装包内容继续包含 Flutter Release 文件、根目录 `NOTICE` 和 `licenses` 目录。
- 安装脚本使用现有 `client/windows/runner/resources/app_icon.ico`。
- 构建脚本使用 PowerShell 7.3+，CI 运行在 `windows-2022`。
- 产物目录继续使用 `dist/vpk/`，以减少发布和文档路径变化。

## 方案

### 完全迁移到 Inno Setup

新增版本化参数驱动的 Inno Setup 脚本，由 `Build.ps1` 生成临时 payload 和 ZIP，再调用 `ISCC.exe` 生成安装包。安装、卸载、快捷方式和静默参数全部由 Inno Setup 处理。删除 Velopack、MSI 定制和 C# 外壳。该方案只有一套安装行为，维护成本最低，采用此方案。

### Inno Setup 与 MSI 并存

同时维护 Inno Setup 和现有 MSI，测试两套安装行为并在发布时上传三类安装产物。兼容旧部署方式，但需要继续维护 Velopack 和 MSI 定制逻辑，超出当前目标。

### Inno Setup 封装 MSI

让 Inno Setup 只负责启动或携带 MSI，保留现有 MSI 作为安装核心。安装行为仍由 MSI 和 Velopack 决定，无法达成安装包统一由 Inno Setup 编写的目标。

## 安装行为

- 默认安装目录为用户本地应用目录下的 `PictrelMesh`。
- 安装目录选择器允许选择父目录，脚本在末尾补全 `PictrelMesh`，已经包含该目录名时不重复追加。
- 开始菜单创建 `PictrelMesh` 启动快捷方式和 `卸载 PictrelMesh` 快捷方式。
- 卸载时删除安装目录和程序文件，默认保留个人配置目录。
- 传入 `DELETECONFIG=1` 时删除 `server.json`、`share.json`、`theme.txt`，并在为空时删除配置目录。
- ` /VERYSILENT /SUPPRESSMSGBOXES` 用于 CI 或无人值守安装，`/DIR=` 用于指定安装位置，卸载程序支持同样的无人值守参数。

## 构建与发布

`client/windows/installer/Build.ps1` 负责检查版本和 Release 文件、复制 payload、生成便携 ZIP、调用 `ISCC.exe`，并将输出复制到 `dist/vpk/`。`Test.ps1` 通过安装包实际安装和卸载，检查注册表卸载项、快捷方式、安装文件哈希、配置保留和显式配置删除。

GitHub Actions 删除 .NET、Velopack 和 vpk 的安装步骤，使用 Chocolatey 安装固定版本的 Inno Setup，并继续运行 Flutter 分析、测试、Windows Release 构建、打包、安装测试和 artifact 上传。发布 job 上传 `-Setup.exe` 与 `.zip`。

## 留给实施者的事项

- 编写 Inno Setup 脚本和对应的 PowerShell 构建、测试流程。
- 更新 GitHub Actions 的工具安装、artifact 路径和 Release 命令。
- 删除只服务于 Velopack/MSI 的脚本和源文件。
- 更新 README 中的安装包说明、构建依赖、命令行示例和发布说明。
- 使用本机可用的 Flutter、Inno Setup 和 PowerShell 完成构建验证，无法运行的检查需在交付时明确说明。
