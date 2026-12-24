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
        D3D11_TEXTURE2D_DESC texture{};
        texture.Width = sw;
        texture.Height = sh;
        texture.MipLevels = texture.ArraySize = texture.SampleDesc.Count = 1;
        texture.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        texture.Usage = D3D11_USAGE_STAGING;
        texture.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        if (FAILED(device->CreateTexture2D(&texture, nullptr, &staging))) return false;
        source_width = sw;
        source_height = sh;
        width = w;
        height = h;
        cache.resize(w * h);
        for (unsigned x = 0; x < w; ++x) columns.push_back(x * sw / w);
        return true;
      }
    }
  }

  bool read(uint8_t* dest) {
    DXGI_OUTDUPL_FRAME_INFO info{};
    ComPtr<IDXGIResource> resource;
    HRESULT hr = output->AcquireNextFrame(valid ? 0 : 150, &info, &resource);
    if (SUCCEEDED(hr)) {
      ComPtr<ID3D11Texture2D> frame;
      hr = resource.As(&frame);
      if (SUCCEEDED(hr)) context->CopyResource(staging.Get(), frame.Get());
      output->ReleaseFrame();
      if (FAILED(hr)) return false;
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
      valid = true;
    } else if (hr != DXGI_ERROR_WAIT_TIMEOUT || !valid) return false;
    memcpy(dest, cache.data(), cache.size() * sizeof(uint32_t));
    return true;
  }
};

extern "C" Desktop* desktop_open(HMONITOR target, unsigned sw, unsigned sh, unsigned w, unsigned h) noexcept {
  try {
    auto d = std::make_unique<Desktop>();
    return d->initialize(target, sw, sh, w, h) ? d.release() : nullptr;
  } catch (const std::bad_alloc&) { return nullptr; }
}
extern "C" bool desktop_read(Desktop* d, uint8_t* dest) { return d->read(dest); }
extern "C" void desktop_close(Desktop* d) { delete d; }
