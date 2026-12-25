#define NOMINMAX
#include "processor.h"
#include "adapter.h"
#include <d3d10.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mftransform.h>
#include <codecapi.h>
#include <wmcodecdsp.h>
#include <memory>
#include <cstdint>

using Microsoft::WRL::ComPtr;

namespace {
struct Decoder {
  ComPtr<ID3D11Device> device;
  ComPtr<ID3D11DeviceContext> context;
  ComPtr<IMFDXGIDeviceManager> manager;
  ComPtr<IMFTransform> transform;
  ComPtr<ID3D11Texture2D> rgb, staging;
  VideoProcessor processor;
  unsigned width = 0, height = 0;
  LONGLONG timestamp = 0;

  bool open(int preference, int& actual) {
    LUID luid{};
    if (!video_device(preference, &device, &context, luid, actual)) return false;
    ComPtr<IDXGIDevice> dxgiDevice;
    if (SUCCEEDED(device.As(&dxgiDevice))) dxgiDevice->SetGPUThreadPriority(3);
    ComPtr<ID3D10Multithread> protect;
    if (FAILED(device.As(&protect))) return false;
    protect->SetMultithreadProtected(TRUE);
    UINT token = 0;
    ComPtr<IMFAttributes> attrs;
    ComPtr<IMFMediaType> type;
    if (FAILED(MFCreateDXGIDeviceManager(&token, &manager)) || FAILED(manager->ResetDevice(device.Get(), token)) ||
        FAILED(CoCreateInstance(CLSID_CMSH264DecoderMFT, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&transform))) ||
        FAILED(transform->GetAttributes(&attrs)) || FAILED(attrs->SetUINT32(MF_LOW_LATENCY, TRUE)) ||
        FAILED(transform->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, reinterpret_cast<ULONG_PTR>(manager.Get()))) ||
        FAILED(MFCreateMediaType(&type)) || FAILED(type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video)) ||
        FAILED(type->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_H264)) || FAILED(type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive)) ||
        FAILED(transform->SetInputType(0, type.Get(), 0)) || !selectOutput()) return false;
    return SUCCEEDED(transform->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)) &&
           SUCCEEDED(transform->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0));
  }

  bool selectOutput() {
    for (DWORD n = 0; n < 32; ++n) {
      ComPtr<IMFMediaType> type;
      GUID subtype{};
      if (FAILED(transform->GetOutputAvailableType(0, n, &type))) return false;
      if (FAILED(type->GetGUID(MF_MT_SUBTYPE, &subtype)) || subtype != MFVideoFormat_NV12) continue;
      UINT w = 0, h = 0;
      if (SUCCEEDED(MFGetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, &w, &h))) {
        MFVideoArea area{};
        if (SUCCEEDED(type->GetBlob(MF_MT_MINIMUM_DISPLAY_APERTURE, reinterpret_cast<UINT8*>(&area), sizeof(area), nullptr)) &&
            area.Area.cx > 0 && area.Area.cy > 0 && !area.OffsetX.value && !area.OffsetY.value) {
          w = area.Area.cx;
          h = area.Area.cy;
        }
        if (!w || !h || w > 3840 || h > 2160) return false;
        width = w;
        height = h;
      }
      rgb.Reset();
      staging.Reset();
      processor = {};
      return SUCCEEDED(transform->SetOutputType(0, type.Get(), 0));
    }
    return false;
  }

  bool decode(const uint8_t* data, unsigned len) {
    ComPtr<IMFSample> sample;
    ComPtr<IMFMediaBuffer> buffer;
    BYTE* dst = nullptr;
    if (FAILED(MFCreateSample(&sample)) || FAILED(MFCreateMemoryBuffer(len, &buffer)) ||
        FAILED(buffer->Lock(&dst, nullptr, nullptr))) return false;
    memcpy(dst, data, len);
    if (FAILED(buffer->Unlock()) || FAILED(buffer->SetCurrentLength(len)) || FAILED(sample->AddBuffer(buffer.Get())) ||
        FAILED(sample->SetSampleTime(timestamp)) || FAILED(sample->SetSampleDuration(166667)) ||
        FAILED(transform->ProcessInput(0, sample.Get(), 0))) return false;
    timestamp += 166667;
    for (int attempt = 0; attempt < 3; ++attempt) {
      MFT_OUTPUT_DATA_BUFFER output{};
      DWORD status = 0;
      HRESULT hr = transform->ProcessOutput(0, 1, &output, &status);
      ComPtr<IMFSample> image;
      image.Attach(output.pSample);
      if (output.pEvents) output.pEvents->Release();
      if (hr == MF_E_TRANSFORM_STREAM_CHANGE && selectOutput()) continue;
      if (FAILED(hr) || !image || !width || !height) return false;
      ComPtr<IMFMediaBuffer> surface;
      ComPtr<IMFDXGIBuffer> dxgi;
      ComPtr<ID3D11Texture2D> texture;
      UINT index = 0;
      if (FAILED(image->GetBufferByIndex(0, &surface)) || FAILED(surface.As(&dxgi)) ||
          FAILED(dxgi->GetResource(IID_PPV_ARGS(&texture))) || FAILED(dxgi->GetSubresourceIndex(&index))) return false;
      D3D11_TEXTURE2D_DESC desc{};
      texture->GetDesc(&desc);
      if (desc.Format != DXGI_FORMAT_NV12 || width > desc.Width || height > desc.Height) return false;
      if (!rgb) {
        if (!processor.open(device.Get(), context.Get(), desc.Width, desc.Height, width, height, 60, true)) return false;
        desc = {};
        desc.Width = width;
        desc.Height = height;
        desc.ArraySize = desc.MipLevels = desc.SampleDesc.Count = 1;
        desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
        desc.BindFlags = D3D11_BIND_RENDER_TARGET;
        if (FAILED(device->CreateTexture2D(&desc, nullptr, &rgb))) return false;
        desc.BindFlags = 0;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        if (FAILED(device->CreateTexture2D(&desc, nullptr, &staging))) return false;
      }
      if (!processor.convert(texture.Get(), index, width, height, rgb.Get())) return false;
      context->CopyResource(staging.Get(), rgb.Get());
      return true;
    }
    return false;
  }
};
}

extern "C" void dxva_close(Decoder* decoder) {
  delete decoder;
  MFShutdown();
  CoUninitialize();
}

extern "C" Decoder* dxva_open(int preference, int* actual) {
  static HMODULE mf = LoadLibraryExW(L"mfplat.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
  if (!mf || FAILED(CoInitializeEx(nullptr, COINIT_MULTITHREADED))) return nullptr;
  if (FAILED(MFStartup(MF_VERSION, MFSTARTUP_LITE))) {
    CoUninitialize();
    return nullptr;
  }
  auto decoder = new (std::nothrow) Decoder();
  if (decoder && decoder->open(preference, *actual)) return decoder;
  dxva_close(decoder);
  return nullptr;
}

extern "C" bool dxva_decode(Decoder* decoder, const uint8_t* data, unsigned len, unsigned* w, unsigned* h) {
  if (!decoder->decode(data, len)) return false;
  *w = decoder->width;
  *h = decoder->height;
  return true;
}

extern "C" bool dxva_copy(Decoder* decoder, uint8_t* out, size_t size) {
  const auto stride = decoder->width * 4;
  if (size != stride * decoder->height) return false;
  D3D11_MAPPED_SUBRESOURCE pixels{};
  if (FAILED(decoder->context->Map(decoder->staging.Get(), 0, D3D11_MAP_READ, 0, &pixels))) return false;
  for (unsigned y = 0; y < decoder->height; ++y)
    memcpy(out + stride * y, static_cast<uint8_t*>(pixels.pData) + y * pixels.RowPitch, stride);
  decoder->context->Unmap(decoder->staging.Get(), 0);
  return true;
}
