#define NOMINMAX
#include <d3d11.h>
#include <d3dcompiler.h>
#include <wrl/client.h>
#include <cstdint>
#include <memory>
#include <chrono>
#include "nvEncodeAPI.h"
#include "processor.h"

using Microsoft::WRL::ComPtr;
struct Desktop;
ID3D11Device* desktop_device(Desktop* desktop, unsigned& width, unsigned& height);
bool desktop_copy(Desktop* desktop, ID3D11Texture2D* texture, bool& ready, bool& changed, unsigned wait);

namespace {
using Clock = std::chrono::steady_clock;
float elapsed(Clock::time_point start) {
  return std::chrono::duration<float, std::milli>(Clock::now() - start).count();
}

const char shader[] = R"(
Texture2D screen : register(t0);
Texture2D pointerMasks : register(t1);
SamplerState linearClamp : register(s0);
cbuffer Position : register(b0) { int2 cursor; float2 pixelSize; };
float4 vertex(uint id : SV_VertexID) : SV_Position {
  return float4(id == 1 ? 3 : -1, id == 2 ? -3 : 1, 0, 1);
}
float4 pixel(float4 pos : SV_Position) : SV_Target {
  float3 color = screen.Sample(linearClamp, pos.xy * pixelSize).rgb;
  int2 p = int2(pos.xy) - cursor;
  [branch] if (all(p >= 0) && all(p < 64)) {
    float3 black = pointerMasks.Load(int3(p, 0)).rgb;
    float3 white = pointerMasks.Load(int3(p + int2(64, 0), 0)).rgb;
    color = lerp(black, white, color);
  }
  return float4(color, 1);
}
)";

D3D11_TEXTURE2D_DESC texture_desc(unsigned w, unsigned h, UINT bind) {
  D3D11_TEXTURE2D_DESC desc{};
  desc.Width = w;
  desc.Height = h;
  desc.MipLevels = desc.ArraySize = desc.SampleDesc.Count = 1;
  desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
  desc.BindFlags = bind;
  return desc;
}

struct Compositor {
  ComPtr<ID3D11Texture2D> source, masks;
  ComPtr<ID3D11ShaderResourceView> screenView, maskView;
  unsigned sourceWidth = 0, sourceHeight = 0;
  std::unique_ptr<VideoProcessor> converter;
  ComPtr<ID3D11Texture2D> overlay;
  ComPtr<ID3D11RenderTargetView> overlayView;

  bool enableNv12(ID3D11Device* gpu, ID3D11DeviceContext* ctx, unsigned w, unsigned h, unsigned fps) {
    auto desc = texture_desc(w, h, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE);
    auto vp = std::make_unique<VideoProcessor>();
    if (!vp->open(gpu, ctx, sourceWidth, sourceHeight, w, h, fps, false) ||
        FAILED(gpu->CreateTexture2D(&desc, nullptr, &overlay)) ||
        FAILED(gpu->CreateRenderTargetView(overlay.Get(), nullptr, &overlayView))) return false;
    converter = std::move(vp);
    return true;
  }
  ComPtr<ID3D11VertexShader> vertex;
  ComPtr<ID3D11PixelShader> pixel;
  ComPtr<ID3D11SamplerState> sampler;
  ComPtr<ID3D11Buffer> constants;
  HDC dc = nullptr;
  HBITMAP bitmap = nullptr;
  void* pixels = nullptr;
  bool ready = false;
  unsigned waitBudget = 0;
  HCURSOR previousCursor = nullptr;
  int previousX = 0, previousY = 0;
  ULONGLONG lastDraw = 0;

  ~Compositor() {
    if (dc) DeleteDC(dc);
    if (bitmap) DeleteObject(bitmap);
  }

  bool open(ID3D11Device* device, unsigned w, unsigned h) {
    sourceWidth = w;
    sourceHeight = h;
    auto desc = texture_desc(w, h, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET);
    auto mask = texture_desc(128, 64, D3D11_BIND_SHADER_RESOURCE);
    D3D11_SAMPLER_DESC filter{};
    filter.Filter = D3D11_FILTER_MIN_MAG_MIP_LINEAR;
    filter.AddressU = filter.AddressV = filter.AddressW = D3D11_TEXTURE_ADDRESS_CLAMP;
    filter.ComparisonFunc = D3D11_COMPARISON_NEVER;
    D3D11_BUFFER_DESC params{};
    params.ByteWidth = 16;
    params.BindFlags = D3D11_BIND_CONSTANT_BUFFER;
    ComPtr<ID3DBlob> vs, ps;
    if (FAILED(D3DCompile(shader, sizeof(shader)-1, nullptr, nullptr, nullptr, "vertex", "vs_4_0", 0, 0, &vs, nullptr)) ||
        FAILED(D3DCompile(shader, sizeof(shader)-1, nullptr, nullptr, nullptr, "pixel", "ps_4_0", 0, 0, &ps, nullptr)) ||
        FAILED(device->CreateVertexShader(vs->GetBufferPointer(), vs->GetBufferSize(), nullptr, &vertex)) ||
        FAILED(device->CreatePixelShader(ps->GetBufferPointer(), ps->GetBufferSize(), nullptr, &pixel)) ||
        FAILED(device->CreateTexture2D(&desc, nullptr, &source)) ||
        FAILED(device->CreateTexture2D(&mask, nullptr, &masks)) ||
        FAILED(device->CreateShaderResourceView(source.Get(), nullptr, &screenView)) ||
        FAILED(device->CreateShaderResourceView(masks.Get(), nullptr, &maskView)) ||
        FAILED(device->CreateBuffer(&params, nullptr, &constants)) ||
        FAILED(device->CreateSamplerState(&filter, &sampler))) return false;
    BITMAPINFO info{};
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = 128;
    info.bmiHeader.biHeight = -64;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    dc = CreateCompatibleDC(nullptr);
    bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &pixels, nullptr, 0);
    return dc && bitmap && pixels && SelectObject(dc, bitmap);
  }

  bool draw(ID3D11DeviceContext* ctx, Desktop* desktop, unsigned w, unsigned h, HCURSOR cursor, int x, int y,
            bool key, bool& skip, ID3D11Texture2D* input, ID3D11RenderTargetView* target, float& captureMs) {
    const auto start = Clock::now();
    bool changed = false;
    const bool moved = cursor != previousCursor || (cursor && (x != previousX || y != previousY));
    if (!desktop_copy(desktop, source.Get(), ready, changed, moved || key ? 0 : waitBudget)) return false;
    captureMs = elapsed(start);
    const auto now = GetTickCount64();
    // Periodic refresh also covers animated cursors and browser decoder watchdogs.
    if (waitBudget && !changed && !moved && !key && now - lastDraw < 500) {
      skip = true;
      return true;
    }
    lastDraw = now;
    previousCursor = cursor;
    previousX = x;
    previousY = y;
    if (converter) {
      if (!cursor) return converter->convert(source.Get(), 0, sourceWidth, sourceHeight, input);
      target = overlayView.Get();
    } else if (!cursor && w == sourceWidth && h == sourceHeight) {
      ctx->CopyResource(input, source.Get());
      return true;
    }
    struct { int x, y; float dx, dy; } position{-64, -64, 1.f / w, 1.f / h};
    // Rendering on black and white preserves both alpha and monochrome cursors.
    if (cursor && PatBlt(dc, 0, 0, 64, 64, BLACKNESS) && PatBlt(dc, 64, 0, 64, 64, WHITENESS) &&
        DrawIconEx(dc, 0, 0, cursor, 0, 0, 0, nullptr, DI_NORMAL | DI_DEFAULTSIZE) &&
        DrawIconEx(dc, 64, 0, cursor, 0, 0, 0, nullptr, DI_NORMAL | DI_DEFAULTSIZE) && GdiFlush()) {
      ctx->UpdateSubresource(masks.Get(), 0, nullptr, pixels, 128 * 4, 0);
      position.x = x;
      position.y = y;
    }
    ctx->UpdateSubresource(constants.Get(), 0, nullptr, &position, 0, 0);
    D3D11_VIEWPORT viewport{0, 0, float(w), float(h), 0, 1};
    ctx->RSSetViewports(1, &viewport);
    ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ctx->VSSetShader(vertex.Get(), nullptr, 0);
    ctx->PSSetShader(pixel.Get(), nullptr, 0);
    ctx->PSSetSamplers(0, 1, sampler.GetAddressOf());
    ctx->PSSetConstantBuffers(0, 1, constants.GetAddressOf());
    ID3D11ShaderResourceView* views[] = {screenView.Get(), maskView.Get()};
    ctx->PSSetShaderResources(0, 2, views);
    ctx->OMSetRenderTargets(1, &target, nullptr);
    ctx->Draw(3, 0);
    ctx->ClearState();
    return !converter || converter->convert(overlay.Get(), 0, w, h, input);
  }
};

struct NvEncoder {
  HMODULE library = nullptr;
  NV_ENCODE_API_FUNCTION_LIST api{};
  void* session = nullptr;
  struct Slot {
    ComPtr<ID3D11Texture2D> input;
    ComPtr<ID3D11RenderTargetView> target;
    ComPtr<ID3D11Query> ready;
    bool key = false;
    NV_ENC_REGISTERED_PTR registration = nullptr;
    NV_ENC_INPUT_PTR mapped = nullptr;
    NV_ENC_OUTPUT_PTR bitstream = nullptr;
    HANDLE done = nullptr;
    Clock::time_point submitted;
    float captureMs = 0, drawMs = 0;
  } slots[4];
  unsigned width, height, frame = 0, head = 0, pending = 0, capacity = 1;
  ComPtr<ID3D11Device> device;
  ComPtr<ID3D11DeviceContext> context;
  std::unique_ptr<Compositor> compositor;

  ~NvEncoder() {
    if (session) {
      for (auto& slot : slots) {
        if (slot.mapped && slot.done) WaitForSingleObject(slot.done, 1000);
        if (slot.mapped) api.nvEncUnmapInputResource(session, slot.mapped);
        if (slot.done) {
          NV_ENC_EVENT_PARAMS params{};
          params.version = NV_ENC_EVENT_PARAMS_VER;
          params.completionEvent = slot.done;
          api.nvEncUnregisterAsyncEvent(session, &params);
        }
        if (slot.registration) api.nvEncUnregisterResource(session, slot.registration);
        if (slot.bitstream) api.nvEncDestroyBitstreamBuffer(session, slot.bitstream);
      }
      api.nvEncDestroyEncoder(session);
      for (auto& slot : slots) if (slot.done) CloseHandle(slot.done);
    }
    if (library) FreeLibrary(library);
  }

  bool find_device() {
    ComPtr<IDXGIFactory1> factory;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory)))) return false;
    for (UINT i = 0;; ++i) {
      ComPtr<IDXGIAdapter1> adapter;
      DXGI_ADAPTER_DESC1 desc{};
      if (FAILED(factory->EnumAdapters1(i, &adapter))) return false;
      if (FAILED(adapter->GetDesc1(&desc)) || desc.VendorId != 0x10de) continue;
      if (SUCCEEDED(D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr, 0,
          nullptr, 0, D3D11_SDK_VERSION, &device, nullptr, nullptr))) return true;
    }
  }

  bool open(Desktop* desktop, unsigned w, unsigned h, unsigned fps, unsigned bitrate, bool game, bool async) {
    library = LoadLibraryExW(L"nvEncodeAPI64.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!library) return false;
    auto create = reinterpret_cast<decltype(&NvEncodeAPICreateInstance)>(
        GetProcAddress(library, "NvEncodeAPICreateInstance"));
    api.version = NV_ENCODE_API_FUNCTION_LIST_VER;
    if (!create || create(&api) != NV_ENC_SUCCESS) return false;
    unsigned sw = 0, sh = 0;
    device = desktop_device(desktop, sw, sh);
    const bool local = device != nullptr;
    if (!local && !find_device()) return false;
    device->GetImmediateContext(&context);
    if (game) {
      ComPtr<IDXGIDevice> dxgi;
      if (SUCCEEDED(device.As(&dxgi))) dxgi->SetGPUThreadPriority(7);
    }
    NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS open{};
    open.version = NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS_VER;
    open.apiVersion = NVENCAPI_VERSION;
    open.deviceType = NV_ENC_DEVICE_TYPE_DIRECTX;
    open.device = device.Get();
    void* opened = nullptr;
    if (api.nvEncOpenEncodeSessionEx(&open, &opened) != NV_ENC_SUCCESS) return false;
    session = opened;

    NV_ENC_INITIALIZE_PARAMS init{};
    init.version = NV_ENC_INITIALIZE_PARAMS_VER;
    init.encodeGUID = NV_ENC_CODEC_H264_GUID;
    init.presetGUID = game ? NV_ENC_PRESET_P1_GUID : NV_ENC_PRESET_P2_GUID;
    init.tuningInfo = NV_ENC_TUNING_INFO_ULTRA_LOW_LATENCY;
    init.darWidth = init.encodeWidth = width = w;
    init.darHeight = init.encodeHeight = height = h;
    // OpenH264 accepts up to Level 5.2. Only rate control uses this timebase;
    // the viewer's pull clock still drives every encode at the negotiated rate.
    const unsigned blocks = ((w + 15) / 16) * ((h + 15) / 16);
    const unsigned timebase = blocks * fps > 2073600 ? 60 : fps;
    init.frameRateNum = timebase;
    init.frameRateDen = 1;
    init.enablePTD = 1;
    if (async && local) {
      init.enableEncodeAsync = 1;
      capacity = 4;
    }
    NV_ENC_PRESET_CONFIG preset{};
    preset.version = NV_ENC_PRESET_CONFIG_VER;
    preset.presetCfg.version = NV_ENC_CONFIG_VER;
    if (api.nvEncGetEncodePresetConfigEx(session, init.encodeGUID, init.presetGUID,
        init.tuningInfo, &preset) != NV_ENC_SUCCESS) return false;
    auto& config = preset.presetCfg;
    config.profileGUID = NV_ENC_H264_PROFILE_BASELINE_GUID;
    config.gopLength = fps * 3;
    config.frameIntervalP = 1;
    auto& rc = config.rcParams;
    rc.rateControlMode = NV_ENC_PARAMS_RC_CBR;
    rc.averageBitRate = rc.maxBitRate = uint32_t(uint64_t(bitrate) * timebase / fps);
    rc.vbvInitialDelay = rc.vbvBufferSize = 3 * bitrate / fps;
    rc.enableLookahead = 0;
    rc.lookaheadDepth = 0;
    rc.zeroReorderDelay = 1;
    if (game) {
      rc.multiPass = NV_ENC_MULTI_PASS_DISABLED;
      rc.enableAQ = rc.enableTemporalAQ = 0;
    }
    auto& avc = config.encodeCodecConfig.h264Config;
    avc.idrPeriod = config.gopLength;
    avc.repeatSPSPPS = 1;
    avc.h264VUIParameters.bitstreamRestrictionFlag = 1;
    avc.entropyCodingMode = NV_ENC_H264_ENTROPY_CODING_MODE_CAVLC;
    init.encodeConfig = &config;
    if (api.nvEncInitializeEncoder(session, &init) != NV_ENC_SUCCESS) return false;

    if (local) {
      compositor = std::make_unique<Compositor>();
      if (!compositor->open(device.Get(), sw, sh)) compositor.reset();
      else if (game) compositor->waitBudget = (1000 / fps) - 2;
    }
    auto desc = texture_desc(w, h, D3D11_BIND_RENDER_TARGET);
    const bool nv12 = async && compositor && !GetEnvironmentVariableW(L"MESH_DISABLE_NV12", nullptr, 0) &&
        compositor->enableNv12(device.Get(), context.Get(), w, h, fps);
    if (nv12) {
      desc.Format = DXGI_FORMAT_NV12;
      ComPtr<ID3D11Texture2D> probe;
      if (FAILED(device->CreateTexture2D(&desc, nullptr, &probe)) ||
          !compositor->converter->convert(compositor->source.Get(), 0, sw, sh, probe.Get()) ||
          !compositor->converter->convert(compositor->overlay.Get(), 0, w, h, probe.Get())) return false;
    }
    for (unsigned i = 0; i < capacity; ++i) {
      auto& slot = slots[i];
      if (FAILED(device->CreateTexture2D(&desc, nullptr, &slot.input)) ||
          (!nv12 && FAILED(device->CreateRenderTargetView(slot.input.Get(), nullptr, &slot.target)))) return false;
      NV_ENC_REGISTER_RESOURCE resource{};
      resource.version = NV_ENC_REGISTER_RESOURCE_VER;
      resource.resourceType = NV_ENC_INPUT_RESOURCE_TYPE_DIRECTX;
      resource.resourceToRegister = slot.input.Get();
      resource.width = w;
      resource.height = h;
      resource.bufferFormat = nv12 ? NV_ENC_BUFFER_FORMAT_NV12 : NV_ENC_BUFFER_FORMAT_ARGB;
      if (api.nvEncRegisterResource(session, &resource) != NV_ENC_SUCCESS) return false;
      slot.registration = resource.registeredResource;
      NV_ENC_CREATE_BITSTREAM_BUFFER buffer{};
      buffer.version = NV_ENC_CREATE_BITSTREAM_BUFFER_VER;
      if (api.nvEncCreateBitstreamBuffer(session, &buffer) != NV_ENC_SUCCESS) return false;
      slot.bitstream = buffer.bitstreamBuffer;
      if (init.enableEncodeAsync) {
        D3D11_QUERY_DESC query{D3D11_QUERY_EVENT, 0};
        if (FAILED(device->CreateQuery(&query, &slot.ready))) return false;
        NV_ENC_EVENT_PARAMS params{};
        params.version = NV_ENC_EVENT_PARAMS_VER;
        params.completionEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        if (!params.completionEvent) return false;
        if (api.nvEncRegisterAsyncEvent(session, &params) != NV_ENC_SUCCESS) {
          CloseHandle(params.completionEvent);
          return false;
        }
        slot.done = params.completionEvent;
      }
    }
    return true;
  }

  bool encode(Slot& slot) {
    if (slot.done) ResetEvent(slot.done);
    NV_ENC_MAP_INPUT_RESOURCE map{};
    map.version = NV_ENC_MAP_INPUT_RESOURCE_VER;
    map.registeredResource = slot.registration;
    if (api.nvEncMapInputResource(session, &map) != NV_ENC_SUCCESS) return false;
    NV_ENC_PIC_PARAMS pic{};
    pic.version = NV_ENC_PIC_PARAMS_VER;
    pic.pictureStruct = NV_ENC_PIC_STRUCT_FRAME;
    pic.inputWidth = width;
    pic.inputHeight = height;
    pic.inputBuffer = map.mappedResource;
    pic.bufferFmt = map.mappedBufferFmt;
    pic.outputBitstream = slot.bitstream;
    pic.completionEvent = slot.done;
    pic.inputTimeStamp = frame++;
    if (slot.key) pic.encodePicFlags = NV_ENC_PIC_FLAG_FORCEIDR | NV_ENC_PIC_FLAG_OUTPUT_SPSPPS;
    if (api.nvEncEncodePicture(session, &pic) != NV_ENC_SUCCESS) {
      api.nvEncUnmapInputResource(session, map.mappedResource);
      return false;
    }
    slot.mapped = map.mappedResource;
    return true;
  }
};
}  // namespace

extern "C" NvEncoder* nvenc_open(Desktop* desktop, unsigned w, unsigned h, unsigned fps,
                                unsigned bitrate, bool game, bool* direct) noexcept {
  try {
    auto encoder = std::make_unique<NvEncoder>();
    if (!encoder->open(desktop, w, h, fps, bitrate, game, game)) {
      if (!game || encoder->capacity == 1) return nullptr;
      encoder.reset(new NvEncoder());
      if (!encoder->open(desktop, w, h, fps, bitrate, game, false)) return nullptr;
    }
    *direct = encoder->compositor != nullptr;
    return encoder.release();
  } catch (const std::bad_alloc&) { return nullptr; }
}

extern "C" int nvenc_mode(NvEncoder* enc) {
  if (enc->capacity == 1) return 0;
  return enc->compositor && enc->compositor->converter ? 2 : 1;
}

extern "C" int nvenc_submit(NvEncoder* enc, Desktop* desktop, const uint8_t* pixels,
                             HCURSOR cursor, int x, int y, bool key) {
  if (enc->pending >= enc->capacity) return -1;
  auto& slot = enc->slots[(enc->head + enc->pending) % enc->capacity];
  const auto start = Clock::now();
  if (enc->compositor) {
    bool skip = false;
    if (!desktop || !enc->compositor->draw(enc->context.Get(), desktop, enc->width, enc->height,
        cursor, x, y, key, skip, slot.input.Get(), slot.target.Get(), slot.captureMs)) return -1;
    if (skip) return 0;
  } else {
    if (!pixels) return -1;
    enc->context->UpdateSubresource(slot.input.Get(), 0, nullptr, pixels, enc->width * 4, 0);
  }
  slot.drawMs = elapsed(start) - slot.captureMs;
  slot.key = key || (enc->frame == 0 && enc->pending == 0);
  slot.submitted = Clock::now();
  if (slot.ready) {
    enc->context->End(slot.ready.Get());
    enc->context->Flush();
  } else if (!enc->encode(slot)) return -1;
  ++enc->pending;
  return 1;
}

extern "C" int nvenc_receive(NvEncoder* enc, unsigned wait, const uint8_t** bytes, unsigned* size, float* stages) {
  if (!enc->pending) return -1;
  auto& slot = enc->slots[enc->head];
  // Drop only unencoded, superseded frames. Submitted pictures may already be H.264 references.
  if (!slot.mapped && !slot.key && enc->pending > 1 && elapsed(slot.submitted) > 32) {
    auto& newer = enc->slots[(enc->head + 1) % enc->capacity];
    if (enc->context->GetData(newer.ready.Get(), nullptr, 0, D3D11_ASYNC_GETDATA_DONOTFLUSH) == S_OK) {
      enc->head = (enc->head + 1) % enc->capacity;
      --enc->pending;
      return 2;
    }
  }
  // Mapping an unfinished D3D11 texture can stall the capture thread behind the game's GPU queue.
  for (unsigned n = 0; n < enc->pending; ++n) {
    auto& next = enc->slots[(enc->head + n) % enc->capacity];
    if (next.mapped) continue;
    for (;;) {
      BOOL complete = FALSE;
      HRESULT hr = enc->context->GetData(next.ready.Get(), &complete, sizeof(complete), 0);
      if ((hr == S_OK && complete) || (n == 0 && elapsed(next.submitted) >= 50)) {
        if (!enc->encode(next)) return -1;
        break;
      }
      if (FAILED(hr) || elapsed(next.submitted) >= 1000) return -1;
      if (n != 0) break;
      Sleep(1);
      if (wait < 1000) return 0;
    }
    if (!next.mapped) break;
  }
  if (slot.done) {
    DWORD status = WaitForSingleObject(slot.done, wait);
    if (status == WAIT_TIMEOUT && wait < 1000 && elapsed(slot.submitted) < 1000) return 0;
    if (status != WAIT_OBJECT_0) return -1;
  }
  NV_ENC_LOCK_BITSTREAM lock{};
  lock.version = NV_ENC_LOCK_BITSTREAM_VER;
  lock.outputBitstream = slot.bitstream;
  lock.doNotWait = slot.done != nullptr;
  if (enc->api.nvEncLockBitstream(enc->session, &lock) != NV_ENC_SUCCESS) return -1;
  stages[0] = slot.captureMs;
  stages[1] = slot.drawMs;
  stages[2] = elapsed(slot.submitted);
  *bytes = static_cast<const uint8_t*>(lock.bitstreamBufferPtr);
  *size = lock.bitstreamSizeInBytes;
  return 1;
}

extern "C" bool nvenc_frame(NvEncoder* enc, Desktop* desktop, const uint8_t* pixels,
                            HCURSOR cursor, int x, int y, bool key, const uint8_t** bytes, unsigned* size) {
  float stages[3];
  return nvenc_submit(enc, desktop, pixels, cursor, x, y, key) == 1 && nvenc_receive(enc, 1000, bytes, size, stages) == 1;
}

extern "C" bool nvenc_unlock(NvEncoder* enc) {
  auto& slot = enc->slots[enc->head];
  const auto unlocked = enc->api.nvEncUnlockBitstream(enc->session, slot.bitstream);
  const auto unmapped = enc->api.nvEncUnmapInputResource(enc->session, slot.mapped);
  slot.mapped = nullptr;
  enc->head = (enc->head + 1) % enc->capacity;
  --enc->pending;
  return unlocked == NV_ENC_SUCCESS && unmapped == NV_ENC_SUCCESS;
}
extern "C" void nvenc_close(NvEncoder* encoder) { delete encoder; }
