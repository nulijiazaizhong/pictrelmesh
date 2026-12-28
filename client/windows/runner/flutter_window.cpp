#include "flutter_window.h"

#include <atomic>
#include <optional>
#include <string>
#include <windows.h>
#include <shellapi.h>
#include <shlwapi.h>
#include <winhttp.h>
#include <flutter/method_channel.h>
#include <flutter/standard_method_codec.h>

#include "flutter/generated_plugin_registrant.h"
#include "utils.h"
#include <flutter_plugin_registrar.h>

extern "C" {
size_t mesh_displays(char* buffer, size_t capacity);
void mesh_set_notifier(void (*callback)());
const void* mesh_acquire(const uint8_t** pixels, size_t* width, size_t* height);
void mesh_release(const void* handle);
}

namespace {
std::string UpdateProxy() {
  WINHTTP_CURRENT_USER_IE_PROXY_CONFIG config{};
  if (!WinHttpGetIEProxyConfigForCurrentUser(&config)) return {};
  std::string proxy;
  if (config.lpszProxy && (!config.lpszProxyBypass ||
      !PathMatchSpecW(L"api.github.com", config.lpszProxyBypass))) {
    proxy = Utf8FromUtf16(config.lpszProxy);
  }
  GlobalFree(config.lpszProxy);
  GlobalFree(config.lpszProxyBypass);
  GlobalFree(config.lpszAutoConfigUrl);
  return proxy;
}

FlutterDesktopTextureRegistrarRef textures = nullptr;
int64_t texture_id = -1;
std::atomic<bool> frame_pending{false};

struct Frame {
  FlutterDesktopPixelBuffer buffer{};
  const void* handle;
};

const FlutterDesktopPixelBuffer* AcquireFrame(size_t, size_t, void*) {
  // Re-arm before reading the latest frame so a concurrent publish can schedule the next vsync.
  frame_pending.store(false);
  auto frame = std::make_unique<Frame>();
  auto& buffer = frame->buffer;
  frame->handle = mesh_acquire(&buffer.buffer, &buffer.width, &buffer.height);
  if (!frame->handle) return nullptr;
  buffer.release_callback = [](void* context) {
    std::unique_ptr<Frame> owner(static_cast<Frame*>(context));
    mesh_release(owner->handle);
  };
  buffer.release_context = frame.release();
  return &buffer;
}

void NotifyFrame() {
  if (frame_pending.exchange(true)) return;
  if (!FlutterDesktopTextureRegistrarMarkExternalTextureFrameAvailable(textures, texture_id)) {
    frame_pending.store(false);
  }
}

void ReleaseTexture() {
  mesh_set_notifier(nullptr);
  frame_pending.store(false);
  if (texture_id >= 0) {
    FlutterDesktopTextureRegistrarUnregisterExternalTexture(textures, texture_id, nullptr, nullptr);
    texture_id = -1;
  }
}
}  // namespace

FlutterWindow::FlutterWindow(const flutter::DartProject& project)
    : project_(project) {}

FlutterWindow::~FlutterWindow() {}

bool FlutterWindow::OnCreate() {
  if (!Win32Window::OnCreate()) {
    return false;
  }

  RECT frame = GetClientArea();

  // The size here must match the window dimensions to avoid unnecessary surface
  // creation / destruction in the startup path.
  flutter_controller_ = std::make_unique<flutter::FlutterViewController>(
      frame.right - frame.left, frame.bottom - frame.top, project_);
  // Ensure that basic setup of the controller was successful.
  if (!flutter_controller_->engine() || !flutter_controller_->view()) {
    return false;
  }
  RegisterPlugins(flutter_controller_->engine());
  textures = FlutterDesktopRegistrarGetTextureRegistrar(
      flutter_controller_->engine()->GetRegistrarForPlugin("PictrelMeshVideo"));
  flutter::MethodChannel<> window(flutter_controller_->engine()->messenger(),
      "pictrelmesh/window", &flutter::StandardMethodCodec::GetInstance());
  window.SetMethodCallHandler([this](const auto& call, auto result) {
    HWND hwnd = GetHandle();
    if (call.method_name() == "updateProxy") {
      result->Success(flutter::EncodableValue(UpdateProxy()));
      return;
    } else if (call.method_name() == "theme") {
      if (const auto* mode = std::get_if<std::string>(call.arguments())) {
        SetThemeMode(*mode);
      }
    } else if (call.method_name() == "closeForUpdate") {
      PostMessage(hwnd, WM_CLOSE, 0, 0);
    } else if (call.method_name() == "openRelease") {
      const auto* url = std::get_if<std::string>(call.arguments());
      if (!url || url->rfind("https://github.com/nulijiazaizhong/pictrelmesh/releases/tag/v", 0) != 0) {
        result->Error("release", "Invalid release URL");
        return;
      }
      const auto opened = ShellExecuteA(hwnd, "open", url->c_str(), nullptr, nullptr, SW_SHOWNORMAL);
      result->Success(flutter::EncodableValue(reinterpret_cast<INT_PTR>(opened) > 32));
      return;
    } else if (call.method_name() == "displays") {
      char layout[4096];
      const auto size = mesh_displays(layout, sizeof(layout));
      result->Success(flutter::EncodableValue(std::string(layout, size)));
      return;
    } else if (call.method_name() == "texture") {
      ReleaseTexture();
      FlutterDesktopTextureInfo info{};
      info.type = kFlutterDesktopPixelBufferTexture;
      info.pixel_buffer_config.callback = AcquireFrame;
      texture_id = FlutterDesktopTextureRegistrarRegisterExternalTexture(textures, &info);
      if (texture_id < 0) {
        result->Error("texture", "Could not register video texture");
        return;
      }
      mesh_set_notifier(NotifyFrame);
      NotifyFrame();
      result->Success(flutter::EncodableValue(texture_id));
      return;
    } else if (call.method_name() == "releaseTexture") {
      ReleaseTexture();
    } else if (call.method_name() == "enter" && !window_style_) {
      placement_.length = sizeof(placement_);
      GetWindowPlacement(hwnd, &placement_);
      window_style_ = GetWindowLongPtr(hwnd, GWL_STYLE);
      MONITORINFO info{};
      info.cbSize = sizeof(info);
      GetMonitorInfo(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &info);
      const RECT& r = info.rcMonitor;
      SetWindowLongPtr(hwnd, GWL_STYLE, window_style_ & ~WS_OVERLAPPEDWINDOW);
      SetWindowPos(hwnd, HWND_TOP, r.left, r.top, r.right-r.left, r.bottom-r.top,
                   SWP_FRAMECHANGED);
    } else if (call.method_name() == "exit" && window_style_) {
      SetWindowLongPtr(hwnd, GWL_STYLE, window_style_);
      window_style_ = 0;
      SetWindowPlacement(hwnd, &placement_);
      SetWindowPos(hwnd, nullptr, 0, 0, 0, 0,
                   SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
    } else if (call.method_name() == "request") {
      FlashWindow(hwnd, TRUE);
    }
    result->Success();
  });
  SetChildContent(flutter_controller_->view()->GetNativeWindow());

  flutter_controller_->engine()->SetNextFrameCallback([&]() {
    this->Show();
  });

  // Flutter can complete the first frame before the "show window" callback is
  // registered. The following call ensures a frame is pending to ensure the
  // window is shown. It is a no-op if the first frame hasn't completed yet.
  flutter_controller_->ForceRedraw();

  return true;
}

void FlutterWindow::OnDestroy() {
  if (flutter_controller_) {
    ReleaseTexture();
    flutter_controller_ = nullptr;
  }

  Win32Window::OnDestroy();
}

LRESULT
FlutterWindow::MessageHandler(HWND hwnd, UINT const message,
                              WPARAM const wparam,
                              LPARAM const lparam) noexcept {
  // Give Flutter, including plugins, an opportunity to handle window messages.
  if (flutter_controller_) {
    std::optional<LRESULT> result =
        flutter_controller_->HandleTopLevelWindowProc(hwnd, message, wparam,
                                                      lparam);
    if (result) {
      return *result;
    }
  }

  switch (message) {
    case WM_GETMINMAXINFO: {
      auto limits = reinterpret_cast<MINMAXINFO*>(lparam);
      const int dpi = static_cast<int>(GetDpiForWindow(hwnd));
      limits->ptMinTrackSize = {MulDiv(960, dpi, 96), MulDiv(640, dpi, 96)};
      return 0;
    }
    case WM_DISPLAYCHANGE:
      if (flutter_controller_) {
        flutter::MethodChannel<> channel(flutter_controller_->engine()->messenger(),
            "pictrelmesh/window", &flutter::StandardMethodCodec::GetInstance());
        channel.InvokeMethod("displaysChanged", nullptr);
      }
      break;
    case WM_FONTCHANGE:
      flutter_controller_->engine()->ReloadSystemFonts();
      break;
  }

  return Win32Window::MessageHandler(hwnd, message, wparam, lparam);
}
