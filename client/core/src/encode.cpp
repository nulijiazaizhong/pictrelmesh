#define NOMINMAX
#include "adapter.h"
#include "processor.h"
#include <d3d10.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mftransform.h>
#include <codecapi.h>
#include <wmcodecdsp.h>
#include <cstdint>
#include <memory>

using Microsoft::WRL::ComPtr;

namespace {
struct Encoder {
  ComPtr<ID3D11Device> device;
  ComPtr<ID3D11DeviceContext> context;
  ComPtr<IMFDXGIDeviceManager> manager;
  ComPtr<IMFActivate> activation;
  ComPtr<IMFTransform> transform;
  ComPtr<IMFMediaEventGenerator> events;
  ComPtr<ICodecAPI> codec;
  ComPtr<ID3D11Texture2D> input;
  VideoProcessor processor;
  D3D11_TEXTURE2D_DESC desc{};
  LONGLONG timestamp = 0, duration = 0;
  unsigned credits = 0;

  ~Encoder() {
    if (transform) {
      transform->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
      transform->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
    }
    if (activation) activation->ShutdownObject();
  }

  bool option(const GUID& key, ULONG value, bool flag = false) {
    if (!codec) return false;
    VARIANT v{};
    v.vt = flag ? VT_BOOL : VT_UI4;
    if (flag) v.boolVal = value ? VARIANT_TRUE : VARIANT_FALSE;
    else v.ulVal = value;
    return SUCCEEDED(codec->SetValue(&key, &v));
  }

  bool open(int kind, unsigned w, unsigned h, unsigned fps, unsigned bitrate) {
    LUID luid{};
    int actual = 0;
    if (!video_device(kind, &device, &context, luid, actual)) return false;
    ComPtr<ID3D10Multithread> protect;
    if (FAILED(device.As(&protect))) return false;
    protect->SetMultithreadProtected(TRUE);
    auto enumerate = reinterpret_cast<decltype(&MFTEnum2)>(GetProcAddress(GetModuleHandleW(L"mfplat.dll"), "MFTEnum2"));
    ComPtr<IMFAttributes> filter;
    if (!enumerate || FAILED(MFCreateAttributes(&filter, 1)) ||
        FAILED(filter->SetBlob(MFT_ENUM_ADAPTER_LUID, reinterpret_cast<BYTE*>(&luid), sizeof(luid)))) return false;
    MFT_REGISTER_TYPE_INFO in{MFMediaType_Video, MFVideoFormat_NV12}, out{MFMediaType_Video, MFVideoFormat_H264};
    IMFActivate** list = nullptr;
    UINT count = 0;
    if (FAILED(enumerate(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
        &in, &out, filter.Get(), &list, &count))) return false;
    for (UINT i = 0; i < count; ++i) {
      if (!transform && SUCCEEDED(list[i]->ActivateObject(IID_PPV_ARGS(&transform)))) activation = list[i];
      list[i]->Release();
    }
    CoTaskMemFree(list);
    ComPtr<IMFAttributes> attrs;
    UINT token = 0;
    if (!transform || FAILED(transform->GetAttributes(&attrs)) || FAILED(attrs->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK, TRUE)) ||
        FAILED(transform.As(&events)) || FAILED(MFCreateDXGIDeviceManager(&token, &manager)) ||
        FAILED(manager->ResetDevice(device.Get(), token)) ||
        FAILED(transform->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, reinterpret_cast<ULONG_PTR>(manager.Get())))) return false;
    attrs->SetUINT32(MF_LOW_LATENCY, TRUE);
    transform.As(&codec);
    option(CODECAPI_AVLowLatencyMode, 1, true);
    option(CODECAPI_AVEncMPVDefaultBPictureCount, 0);
    option(CODECAPI_AVEncMPVGOPSize, fps * 3);
    option(CODECAPI_AVEncCommonRateControlMode, eAVEncCommonRateControlMode_CBR);
    option(CODECAPI_AVEncCommonQualityVsSpeed, 0);
    const auto blocks = ((w+15)/16)*((h+15)/16);
    const auto rate = blocks*fps > 2073600 ? 60u : fps;
    for (bool output : {true, false}) {
      ComPtr<IMFMediaType> type;
      if (FAILED(MFCreateMediaType(&type)) || FAILED(type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video)) ||
          FAILED(type->SetGUID(MF_MT_SUBTYPE, output ? MFVideoFormat_H264 : MFVideoFormat_NV12)) ||
          FAILED(type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive)) ||
          FAILED(MFSetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, w, h)) ||
          FAILED(MFSetAttributeRatio(type.Get(), MF_MT_FRAME_RATE, rate, 1)) ||
          FAILED(MFSetAttributeRatio(type.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1))) return false;
      if (output) {
        type->SetUINT32(MF_MT_AVG_BITRATE, UINT32(uint64_t(bitrate)*rate/fps));
        type->SetUINT32(MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base);
        if (FAILED(transform->SetOutputType(0, type.Get(), 0))) return false;
      } else if (FAILED(transform->SetInputType(0, type.Get(), 0))) return false;
    }
    duration = 10000000 / rate;
    desc.Width = w;
    desc.Height = h;
    desc.ArraySize = desc.MipLevels = desc.SampleDesc.Count = 1;
    desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
    desc.BindFlags = D3D11_BIND_RENDER_TARGET;
    if (FAILED(device->CreateTexture2D(&desc, nullptr, &input)) || !processor.open(device.Get(), context.Get(), w, h, w, h, fps, false)) return false;
    desc.Format = DXGI_FORMAT_NV12;
    return SUCCEEDED(transform->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)) &&
           SUCCEEDED(transform->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0));
  }

  bool wait(bool output) {
    if (!output && credits) return true;
    const auto until = GetTickCount64() + (timestamp > duration ? 250 : 1500);
    while (GetTickCount64() < until) {
      ComPtr<IMFMediaEvent> event;
      HRESULT hr = events->GetEvent(MF_EVENT_FLAG_NO_WAIT, &event);
      if (hr == MF_E_NO_EVENTS_AVAILABLE) { Sleep(1); continue; }
      MediaEventType type{};
      HRESULT status = S_OK;
      if (FAILED(hr) || FAILED(event->GetType(&type)) || FAILED(event->GetStatus(&status)) || FAILED(status) || type == MEError) return false;
      if (type == METransformNeedInput) {
        ++credits;
        if (!output) return true;
      }
      if (type == METransformHaveOutput) return output;
    }
    return false;
  }

  unsigned frame(const uint8_t* bgra, bool key, uint8_t* bytes, unsigned capacity) {
    if (!wait(false)) return 0;
    ComPtr<ID3D11Texture2D> surface;
    ComPtr<IMFMediaBuffer> buffer;
    ComPtr<IMFSample> sample;
    context->UpdateSubresource(input.Get(), 0, nullptr, bgra, desc.Width * 4, 0);
    if (FAILED(device->CreateTexture2D(&desc, nullptr, &surface)) ||
        !processor.convert(input.Get(), 0, desc.Width, desc.Height, surface.Get()) ||
        FAILED(MFCreateDXGISurfaceBuffer(__uuidof(ID3D11Texture2D), surface.Get(), 0, FALSE, &buffer)) ||
        FAILED(buffer->SetCurrentLength(desc.Width * desc.Height * 3 / 2)) || FAILED(MFCreateSample(&sample)) ||
        FAILED(sample->AddBuffer(buffer.Get())) || FAILED(sample->SetSampleTime(timestamp)) ||
        FAILED(sample->SetSampleDuration(duration))) return 0;
    if (key && timestamp && !option(CODECAPI_AVEncVideoForceKeyFrame, 1)) return 0;
    if (FAILED(transform->ProcessInput(0, sample.Get(), 0))) return 0;
    --credits;
    timestamp += duration;
    if (!wait(true)) return 0;
    MFT_OUTPUT_DATA_BUFFER result{};
    DWORD flags = 0;
    HRESULT hr = transform->ProcessOutput(0, 1, &result, &flags);
    ComPtr<IMFSample> encoded;
    if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
      if (result.pEvents) result.pEvents->Release();
      if (result.pSample) result.pSample->Release();
      result = {};
      ComPtr<IMFMediaType> type;
      GUID subtype{};
      if (FAILED(transform->GetOutputAvailableType(0, 0, &type)) ||
          FAILED(type->GetGUID(MF_MT_SUBTYPE, &subtype)) || subtype != MFVideoFormat_H264 ||
          FAILED(transform->SetOutputType(0, type.Get(), 0)) || !wait(true)) return 0;
      hr = transform->ProcessOutput(0, 1, &result, &flags);
    }
    encoded.Attach(result.pSample);
    if (result.pEvents) result.pEvents->Release();
    ComPtr<IMFMediaBuffer> stream;
    BYTE* data = nullptr;
    DWORD len = 0;
    if (FAILED(hr) || !encoded || FAILED(encoded->ConvertToContiguousBuffer(&stream)) ||
        FAILED(stream->Lock(&data, nullptr, &len))) return 0;
    if (len > capacity || len < 5 || data[0] || data[1] || (data[2] != 1 && (data[2] || data[3] != 1))) len = 0;
    if (len) memcpy(bytes, data, len);
    stream->Unlock();
    return len;
  }
};
}

extern "C" void mft_close(Encoder* encoder) {
  delete encoder;
  MFShutdown();
  CoUninitialize();
}
extern "C" Encoder* mft_open(int kind, unsigned w, unsigned h, unsigned fps, unsigned bitrate) {
  static HMODULE mf = LoadLibraryExW(L"mfplat.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
  if (!mf || FAILED(CoInitializeEx(nullptr, COINIT_MULTITHREADED))) return nullptr;
  if (FAILED(MFStartup(MF_VERSION, MFSTARTUP_LITE))) { CoUninitialize(); return nullptr; }
  auto encoder = new (std::nothrow) Encoder();
  if (encoder && encoder->open(kind, w, h, fps, bitrate)) return encoder;
  mft_close(encoder);
  return nullptr;
}
extern "C" unsigned mft_frame(Encoder* enc, const uint8_t* bgra, bool key, uint8_t* bytes, unsigned capacity) {
  return enc->frame(bgra, key, bytes, capacity);
}
