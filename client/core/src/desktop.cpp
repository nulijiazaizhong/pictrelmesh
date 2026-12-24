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
  ComPtr<ID3D11Texture2D> staging;
  std::vector<uint32_t> cache;
  std::vector<unsigned> columns;
  unsigned width, height, source_width, source_height;
  bool valid = false;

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
        source_width = sw;
        source_height = sh;
        width = w;
        height = h;
        return true;
      }
    }
  }

  bool acquire(bool ready, unsigned wait, ComPtr<ID3D11Texture2D>& frame) {
    DXGI_OUTDUPL_FRAME_INFO info{};
    ComPtr<IDXGIResource> resource;
    HRESULT hr = output->AcquireNextFrame(ready ? wait : 150, &info, &resource);
    if (FAILED(hr)) return ready && hr == DXGI_ERROR_WAIT_TIMEOUT;
    if (SUCCEEDED(resource.As(&frame))) return true;
    output->ReleaseFrame();
    return false;
  }

  bool copy(ID3D11Texture2D* target, bool& ready, bool& changed) {
    ComPtr<ID3D11Texture2D> frame;
    if (!acquire(ready, 0, frame)) return false;
    changed = frame != nullptr;
    if (changed) {
      context->CopyResource(target, frame.Get());
      output->ReleaseFrame();
      ready = true;
    }
    return true;
  }

  bool read(uint8_t* dest) {
    if (!staging) {
      D3D11_TEXTURE2D_DESC texture{};
      texture.Width = source_width;
      texture.Height = source_height;
      texture.MipLevels = texture.ArraySize = texture.SampleDesc.Count = 1;
      texture.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
      texture.Usage = D3D11_USAGE_STAGING;
      texture.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
      if (FAILED(device->CreateTexture2D(&texture, nullptr, &staging))) return false;
      try {
        cache.resize(width * height);
        columns.resize(width);
      } catch (const std::bad_alloc&) { return false; }
      for (unsigned x = 0; x < width; ++x) columns[x] = x * source_width / width;
    }
    bool changed;
    if (!copy(staging.Get(), valid, changed)) return false;
    if (changed) {
      D3D11_MAPPED_SUBRESOURCE mapped{};
      if (FAILED(context->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &mapped))) return false;
      for (unsigned y = 0; y < height; ++y) {
        auto row = static_cast<const uint8_t*>(mapped.pData) + (y * source_height / height) * mapped.RowPitch;
        auto src = reinterpret_cast<const uint32_t*>(row);
        auto dst = cache.data() + y * width;
        if (width == source_width) memcpy(dst, src, width * 4);
        else for (unsigned x = 0; x < width; ++x) dst[x] = src[columns[x]];
      }
      context->Unmap(staging.Get(), 0);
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

bool desktop_acquire(Desktop* desktop, bool ready, ComPtr<ID3D11Texture2D>& frame) {
  // Wait at most half a 90 Hz interval for a fresh presentation.
  return desktop->acquire(ready, 5, frame);
}

void desktop_release(Desktop* desktop) {
  desktop->output->ReleaseFrame();
}

bool desktop_copy(Desktop* desktop, ID3D11Texture2D* texture, bool& ready) {
  bool changed;
  return desktop->copy(texture, ready, changed);
}

extern "C" Desktop* desktop_open(HMONITOR target, unsigned sw, unsigned sh, unsigned w, unsigned h) noexcept {
  try {
    auto d = std::make_unique<Desktop>();
    return d->initialize(target, sw, sh, w, h) ? d.release() : nullptr;
  } catch (const std::bad_alloc&) { return nullptr; }
}
extern "C" bool desktop_read(Desktop* d, uint8_t* dest) { return d->read(dest); }
extern "C" void desktop_close(Desktop* d) { delete d; }
