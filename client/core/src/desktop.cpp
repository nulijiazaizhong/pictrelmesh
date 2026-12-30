#include <d3d11.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <cstdint>
#include <memory>
#include <vector>

using Microsoft::WRL::ComPtr;

struct Desktop {
  ComPtr<ID3D11Device> device;
  ComPtr<ID3D11DeviceContext> context;
  ComPtr<IDXGIOutputDuplication> output;
  ComPtr<ID3D11Texture2D> staging[3];
  uint64_t captureUs[3]{};
  unsigned head = 0, queued = 0;
  bool buffered = false, updated = false;
  std::vector<uint32_t> cache;
  std::vector<unsigned> columns;
  unsigned width, height, source_width, source_height;
  bool valid = false;
  LONGLONG frequency = 0, refreshTicks = 0, lastPresent = 0;

  unsigned nextWait(unsigned budget) const {
    if (!budget || !lastPresent || !frequency) return 0;
    LARGE_INTEGER now{};
    QueryPerformanceCounter(&now);
    const auto age = now.QuadPart - lastPresent;
    // A pull can span several refreshes. Wait for the next boundary plus compositor jitter.
    if (age < 0 || age > frequency / 20 || !refreshTicks) return 0;
    const auto remaining = refreshTicks - age % refreshTicks;
    const auto wait = (remaining * 1000 + frequency - 1) / frequency + 2;
    return wait < budget ? unsigned(wait) : budget;
  }

  bool initialize(HMONITOR target, unsigned sw, unsigned sh, unsigned w, unsigned h) {
    ComPtr<IDXGIFactory1> factory;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory)))) return false;
    for (UINT i = 0;; ++i) {
      ComPtr<IDXGIAdapter1> adapter;
      if (FAILED(factory->EnumAdapters1(i, &adapter))) return false;
      for (UINT j = 0;; ++j) {
        ComPtr<IDXGIOutput> display;
        if (FAILED(adapter->EnumOutputs(j, &display))) break;
        DXGI_OUTPUT_DESC desc{};
        if (FAILED(display->GetDesc(&desc)) || !desc.AttachedToDesktop) continue;
        const auto& bounds = desc.DesktopCoordinates;
        if (desc.Monitor != target || bounds.right - bounds.left != static_cast<LONG>(sw) ||
            bounds.bottom - bounds.top != static_cast<LONG>(sh) ||
            desc.Rotation != DXGI_MODE_ROTATION_IDENTITY) continue;
        ComPtr<IDXGIOutput1> monitor;
        if (FAILED(display.As(&monitor)) || FAILED(D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN,
            nullptr, 0, nullptr, 0, D3D11_SDK_VERSION, &device, nullptr, &context)) ||
            FAILED(monitor->DuplicateOutput(device.Get(), &output))) return false;
        DXGI_OUTDUPL_DESC duplication{};
        output->GetDesc(&duplication);
        const auto rate = duplication.ModeDesc.RefreshRate;
        LARGE_INTEGER clock{};
        QueryPerformanceFrequency(&clock);
        frequency = clock.QuadPart;
        if (rate.Numerator && rate.Denominator) {
          refreshTicks = frequency * rate.Denominator / rate.Numerator;
        } else {
          DEVMODEW mode{};
          mode.dmSize = sizeof(mode);
          const bool known = EnumDisplaySettingsW(desc.DeviceName, ENUM_CURRENT_SETTINGS, &mode) && mode.dmDisplayFrequency > 1;
          refreshTicks = frequency / (known ? mode.dmDisplayFrequency : 60);
        }
        source_width = sw;
        source_height = sh;
        width = w;
        height = h;
        return true;
      }
    }
  }

  bool copy(ID3D11Texture2D* target, bool& ready, bool& changed, unsigned budget = 0) {
    DXGI_OUTDUPL_FRAME_INFO info{};
    ComPtr<IDXGIResource> resource;
    changed = false;
    HRESULT hr = output->AcquireNextFrame(ready ? nextWait(budget) : 150, &info, &resource);
    if (FAILED(hr)) return ready && hr == DXGI_ERROR_WAIT_TIMEOUT;
    const auto present = info.LastPresentTime.QuadPart;
    // Mouse-only notifications have no desktop presentation. The compositor tracks the cursor separately.
    if (!ready || (present && present != lastPresent)) {
      ComPtr<ID3D11Texture2D> frame;
      hr = resource.As(&frame);
      if (SUCCEEDED(hr)) {
        context->CopyResource(target, frame.Get());
        lastPresent = present;
        ready = changed = true;
      }
    }
    return SUCCEEDED(output->ReleaseFrame()) && SUCCEEDED(hr);
  }

  bool read(uint8_t* dest, uint64_t& stamp) {
    const unsigned capacity = buffered ? 3 : 1;
    if (!staging[0]) {
      D3D11_TEXTURE2D_DESC texture{};
      texture.Width = source_width;
      texture.Height = source_height;
      texture.MipLevels = texture.ArraySize = texture.SampleDesc.Count = 1;
      texture.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
      texture.Usage = D3D11_USAGE_STAGING;
      texture.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
      for (unsigned i = 0; i < capacity; ++i) {
        if (FAILED(device->CreateTexture2D(&texture, nullptr, &staging[i]))) return false;
      }
      if (buffered) {
        ComPtr<IDXGIDevice> gpu;
        if (SUCCEEDED(device.As(&gpu))) gpu->SetGPUThreadPriority(7);
      }
      try {
        cache.resize(width * height);
        columns.resize(width);
      } catch (const std::bad_alloc&) { return false; }
      for (unsigned x = 0; x < width; ++x) columns[x] = x * source_width / width;
    }
    updated = false;
    const bool first = !valid;
    if (queued < capacity) {
      bool changed;
      const auto slot = (head + queued) % capacity;
      if (!copy(staging[slot].Get(), valid, changed)) return false;
      if (changed) {
        captureUs[slot] = stamp;
        ++queued;
        if (buffered) context->Flush();
      }
    }
    // Read the newest completed copy without waiting for the discrete GPU on every pull.
    for (unsigned count = queued; count; --count) {
      const auto index = (head + count - 1) % capacity;
      D3D11_MAPPED_SUBRESOURCE mapped{};
      const UINT flags = first || (queued == capacity && count == 1) ? 0 : D3D11_MAP_FLAG_DO_NOT_WAIT;
      HRESULT hr = context->Map(staging[index].Get(), 0, D3D11_MAP_READ, flags, &mapped);
      if (hr == DXGI_ERROR_WAS_STILL_DRAWING) continue;
      if (FAILED(hr)) return false;
      for (unsigned y = 0; y < height; ++y) {
        auto row = static_cast<const uint8_t*>(mapped.pData) + (y * source_height / height) * mapped.RowPitch;
        auto src = reinterpret_cast<const uint32_t*>(row);
        auto dst = cache.data() + y * width;
        if (width == source_width) memcpy(dst, src, width * 4);
        else for (unsigned x = 0; x < width; ++x) dst[x] = src[columns[x]];
      }
      context->Unmap(staging[index].Get(), 0);
      head = (index + 1) % capacity;
      stamp = captureUs[index];
      updated = true;
      queued -= count;
      break;
    }
    memcpy(dest, cache.data(), cache.size() * sizeof(uint32_t));
    return true;
  }
};

ID3D11Device* desktop_device(Desktop* desktop, unsigned& width, unsigned& height) {
  if (!desktop) return nullptr;
  ComPtr<IDXGIDevice> dxgi;
  ComPtr<IDXGIAdapter> adapter;
  DXGI_ADAPTER_DESC desc{};
  if (FAILED(desktop->device.As(&dxgi)) || FAILED(dxgi->GetAdapter(&adapter)) ||
      FAILED(adapter->GetDesc(&desc)) || desc.VendorId != 0x10de) return nullptr;
  width = desktop->source_width;
  height = desktop->source_height;
  return desktop->device.Get();
}

bool desktop_copy(Desktop* desktop, ID3D11Texture2D* texture, bool& ready, bool& changed, unsigned wait) {
  return desktop->copy(texture, ready, changed, wait);
}

extern "C" Desktop* desktop_open(HMONITOR target, unsigned sw, unsigned sh, unsigned w, unsigned h) noexcept {
  try {
    auto d = std::make_unique<Desktop>();
    return d->initialize(target, sw, sh, w, h) ? d.release() : nullptr;
  } catch (const std::bad_alloc&) { return nullptr; }
}
extern "C" void desktop_buffered(Desktop* d) { d->buffered = true; }
extern "C" bool desktop_updated(Desktop* d) { return d->updated; }
extern "C" bool desktop_read(Desktop* d, uint8_t* dest, uint64_t* stamp) {
  if (!d->read(dest, *stamp)) return false;
  if (!d->updated) *stamp = UINT64_MAX;
  return true;
}
extern "C" void desktop_close(Desktop* d) { delete d; }
