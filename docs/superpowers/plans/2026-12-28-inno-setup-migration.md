# Inno Setup Windows 安装包迁移实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 将 PictrelMesh Windows 安装包完全迁移到 Inno Setup，并让本地构建与 GitHub Actions 生成并发布同一格式的安装包。

**Architecture:** `Build.ps1` 负责准备 Flutter Release payload、生成便携 ZIP，并以版本号、payload 路径和输出目录参数调用 `ISCC.exe`。`PictrelMesh.iss` 负责安装目录、文件复制、开始菜单快捷方式、卸载和可选配置清理。`Test.ps1` 通过实际运行 Inno Setup 安装包验证安装、卸载、快捷方式、文件内容和配置行为。

**Tech Stack:** PowerShell 7.3+, Inno Setup 6 `ISCC.exe`, Flutter Windows Release, GitHub Actions Windows 2022, ZIP archive.

**Spec:** `docs/superpowers/specs/2026-12-28-inno-setup-design.md`

## Global Constraints

- 使用仓库内固定的 Inno Setup `.iss` 脚本生成 `PictrelMesh-<version>-Windows-x64-Setup.exe`。
- 保留 `PictrelMesh-<version>-Windows-x64.zip` 便携版产物。
- 安装到用户选择的目录，用户选择父目录时自动追加 `PictrelMesh`。
- 创建开始菜单启动和卸载快捷方式。
- 卸载默认保留 `%APPDATA%\\PictrelMesh`，传入 `DELETECONFIG=1` 时删除三项配置。
- 版本号从 `client/pubspec.yaml` 读取，并检查 `pictrelmesh.exe` 的产品版本。
- 安装包内容包含 Flutter Release 文件、根目录 `NOTICE` 和 `licenses` 目录。
- 使用 `client/windows/runner/resources/app_icon.ico`。
- 构建脚本使用 PowerShell 7.3+，CI 运行在 `windows-2022`。
- 产物目录继续使用 `dist/vpk/`。
- 删除 MSI、Velopack、C# 引导程序和 MSI 定制逻辑。

## Review Focus

- 用户选择父目录或通过 `/DIR=` 指定目录时，安装位置应稳定落到 `PictrelMesh` 子目录。由 Task 1 的 Inno Setup 编译和 Task 3 的安装路径断言覆盖。
- 用户在已有配置的账户上卸载时，默认配置文件应保留。由 Task 1 的卸载脚本和 Task 3 的配置断言覆盖。
- 传入 `DELETECONFIG=1` 时只删除三项 PictrelMesh 配置，并保留无关文件。由 Task 1 的 Pascal Script 和 Task 3 的显式清理断言覆盖。
- 安装包必须包含所有 Flutter、Rust、运行库、`NOTICE` 和 `licenses` 文件。由 Task 2 的 payload 检查和 Task 3 的文件哈希断言覆盖。
- GitHub Actions 运行时不得依赖 vpk 或 MSI 相关工具，Release 资产名必须与本地构建一致。由 Task 4 的静态检查和 workflow 配置检查覆盖。

---

### Task 1: 编写 Inno Setup 安装定义

**Files:**
- Create: `client/windows/installer/PictrelMesh.iss`

**Interfaces:**
- Consumes: `/DMyAppVersion=<semver>`, `/DPayloadDir=<absolute payload path>`, `/DOutputDir=<absolute artifact path>` passed to `ISCC.exe`.
- Produces: `PictrelMesh-<version>-Windows-x64-Setup.exe` in the supplied output directory and an uninstall program registered under the per-user uninstall registry key.

- [ ] **Step 1: Define application metadata and compile-time inputs**

  Add a stable `AppId`, `AppName=PictrelMesh`, `AppVersion={#MyAppVersion}`, x64 installation mode, per-user privileges, the existing application icon, and `OutputBaseFilename=PictrelMesh-{#MyAppVersion}-Windows-x64-Setup`. Require the three `/D` defines so a build cannot silently use an empty payload or version.

- [ ] **Step 2: Define payload installation and shortcuts**

  Add `[Files]` to recursively copy `{#PayloadDir}\*` to `{app}`. Add `[Icons]` entries for `{group}\PictrelMesh` and `{group}\卸载 PictrelMesh`, pointing to the application executable and `{uninstallexe}`. Use the existing icon for the application and installer output.

- [ ] **Step 3: Define uninstall behavior and optional configuration deletion**

  Add Pascal Script handling for the uninstaller. Always remove installed files through Inno Setup. When the uninstaller command line contains `/DELETECONFIG` or `/DELETECONFIG=1`, delete `%APPDATA%\PictrelMesh\server.json`, `share.json`, and `theme.txt`, then remove the configuration directory only when it is empty. Leave unrelated files and all configuration files untouched for the default uninstall.

- [ ] **Step 4: Compile the script independently**

  Run `ISCC.exe /DMyAppVersion=0.10.8 /DPayloadDir=<temporary-payload> /DOutputDir=<temporary-output> client/windows/installer/PictrelMesh.iss` with a minimal payload. Expected result is exit code 0 and a single `PictrelMesh-0.10.8-Windows-x64-Setup.exe`.

### Task 2: Replace the PowerShell packaging script

**Files:**
- Modify: `client/windows/installer/Build.ps1`
- Delete: `client/windows/installer/Customize-Msi.ps1`
- Delete: `client/windows/installer/Setup.cs`

**Interfaces:**
- Consumes: Flutter Release output at `client/build/windows/x64/runner/Release/` and `client/windows/installer/PictrelMesh.iss`.
- Produces: `dist/vpk/PictrelMesh-<version>-Windows-x64-Setup.exe` and `dist/vpk/PictrelMesh-<version>-Windows-x64.zip`.

- [ ] **Step 1: Remove Velopack and MSI preconditions**

  Keep version extraction and the executable product-version check. Keep the required payload file checks. Remove `vpk` validation, MSI customization, C# compilation, and MSI copy steps. Add an `ISCC.exe` lookup that throws a clear error instructing the user to install Inno Setup when the compiler is unavailable.

- [ ] **Step 2: Prepare the payload and portable ZIP**

  Preserve the temporary work directory pattern. Copy the complete Flutter Release directory, `NOTICE`, and `licenses` into `payload`. Create `dist/vpk` and write `PictrelMesh-<version>-Windows-x64.zip` from the payload contents.

- [ ] **Step 3: Invoke Inno Setup and copy the installer**

  Call `ISCC.exe` with `/DMyAppVersion=$version`, `/DPayloadDir=<payload>`, and `/DOutputDir=$root/dist/vpk` against `PictrelMesh.iss`. Fail on a non-zero compiler exit code. Leave only the two final artifacts in `dist/vpk` after the temporary directory is removed.

- [ ] **Step 4: Run the packaging script on a built client**

  Run `pwsh -File client/windows/installer/Build.ps1`. Expected result is the two named artifacts, with no `.msi` or Velopack output.

### Task 3: Rewrite the installation integration test

**Files:**
- Modify: `client/windows/installer/Test.ps1`

**Interfaces:**
- Consumes: the two artifacts produced by `Build.ps1` and a clean Windows user profile.
- Produces: a passing exit code after installing and uninstalling the Inno Setup package twice with different configuration-cleanup options.

- [ ] **Step 1: Replace MSI/Velopack assumptions with Inno Setup paths**

  Change the artifact base directory and remove MSI registry, MSI command, `.msi-installed`, `current`, and Velopack-specific assertions. Locate the Inno Setup uninstall registry entry under the product uninstall key and resolve the generated uninstall executable from the installed directory.

- [ ] **Step 2: Test silent installation and installed content**

  Install with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR="<parent>"`. Assert that the application is installed at `<parent>\PictrelMesh`, the uninstall registry entry has the expected display version and install location, the start-menu application and uninstall shortcuts exist, and every payload file has the same hash in the installed directory.

- [ ] **Step 3: Test default uninstall preserves configuration**

  Create `server.json`, `share.json`, `theme.txt`, and `unrelated.txt` under the current user's application data before installation. Run the generated uninstaller with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART`. Assert that the installation directory, registry entry, and shortcuts are gone while all four configuration files remain.

- [ ] **Step 4: Test explicit configuration deletion**

  Install a second time, run the uninstaller with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DELETECONFIG=1`, and assert that the three named configuration files are deleted while `unrelated.txt` remains. Remove the temporary test directory and configuration fixture on success.

- [ ] **Step 5: Run the integration test**

  Run `pwsh -File client/windows/installer/Test.ps1` under a clean user account. Expected result is a zero exit code with both installation scenarios reported as passed.

### Task 4: Update GitHub Actions and release assets

**Files:**
- Modify: `.github/workflows/windows-release.yml`

**Interfaces:**
- Consumes: `Build.ps1` and `Test.ps1` from Tasks 2 and 3.
- Produces: artifact `PictrelMesh-Windows-x64` containing `-Setup.exe` and `.zip`, and GitHub Release assets with the same two files.

- [ ] **Step 1: Replace the packaging tool setup**

  Remove .NET SDK setup, the vpk tool installation, and the Velopack step name. Install the pinned Inno Setup 6 package with Chocolatey, expose its install directory if needed, and verify `ISCC.exe` is available before packaging.

- [ ] **Step 2: Update packaging and artifact upload**

  Keep the Flutter analysis, tests, and Windows Release build. Rename the packaging step to Inno Setup, run `Build.ps1`, run `Test.ps1`, and upload `dist/vpk/*` as the existing artifact name.

- [ ] **Step 3: Update GitHub Release publishing**

  Change `gh release create` to upload only `$base-Setup.exe` and `$base.zip`. Update release notes to describe the Inno Setup installer and portable ZIP, including silent installation with `/VERYSILENT` and the default configuration-preserving uninstall behavior.

- [ ] **Step 4: Validate workflow references statically**

  Search the workflow for `vpk`, `MSI`, `VELOPACK`, and `Setup.cs`. Expected result is no remaining reference to removed packaging tools or artifacts, while the Inno Setup installation and `Build.ps1` invocation remain present.

### Task 5: Update build and distribution documentation

**Files:**
- Modify: `README.md`

**Interfaces:**
- Consumes: the final artifact names and command-line behavior from Tasks 1–4.
- Produces: documentation matching local build, test, download, and release behavior.

- [ ] **Step 1: Update download assets**

  Replace the MSI download row and description with the Inno Setup `-Setup.exe` asset. Keep the ZIP row and explain that the EXE is the Inno Setup installation wizard.

- [ ] **Step 2: Update local packaging instructions**

  Document installing Inno Setup and running `pwsh -File client/windows/installer/Build.ps1`. Replace the old vpk/MSI description with the two output files in `dist/vpk`.

- [ ] **Step 3: Update silent install and uninstall examples**

  Use `PictrelMesh-<version>-Windows-x64-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR="D:\Apps"` and the generated uninstaller with the same silent switches. Document `/DELETECONFIG=1` for removing the three named configuration files.

- [ ] **Step 4: Update GitHub Actions and release instructions**

  State that the workflow builds, tests, and uploads the Inno Setup EXE and portable ZIP, and remove references to MSI and Velopack.

### Task 6: Verify the final deliverable

**Files:**
- Test: `client/windows/installer/Build.ps1`
- Test: `client/windows/installer/Test.ps1`
- Test: `.github/workflows/windows-release.yml`

**Interfaces:**
- Consumes: all changes from Tasks 1–5.
- Produces: verified local artifacts and a clean working tree except for intended changes.

- [ ] **Step 1: Run repository checks covering the client**

  Run `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `Set-Location client; flutter analyze`, and `flutter test`. Expected result is success for all commands.

- [ ] **Step 2: Build the Windows Release and package it**

  Run `flutter build windows --release`, then `pwsh -File client/windows/installer/Build.ps1`. Verify that the EXE and ZIP exist under `dist/vpk` and that no MSI is generated.

- [ ] **Step 3: Run the end-to-end installer test**

  Run `pwsh -File client/windows/installer/Test.ps1`. Expected result is both silent install/uninstall scenarios pass, including file hashes and configuration behavior.

- [ ] **Step 4: Check the final diff and generated files**

  Run `git status --short` and inspect `git diff --check`. Remove only generated build artifacts created by the verification commands when they are not ignored or required for delivery. Confirm the final diff contains the Inno Setup script, updated PowerShell and workflow files, updated README, and deletion of Velopack/MSI-only files.
