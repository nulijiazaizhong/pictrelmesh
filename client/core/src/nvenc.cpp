#define NOMINMAX
#include <d3d11.h>
#include <d3dcompiler.h>
#include <wrl/client.h>
#include <cstdint>
#include <memory>
#include "nvEncodeAPI.h"

using Microsoft::WRL::ComPtr;
struct Desktop;
ID3D11Device* desktop_device(Desktop* desktop, unsigned& width, unsigned& height);
bool desktop_copy(Desktop* desktop, ID3D11Texture2D* texture, bool& ready);
bool desktop_acquire(Desktop* desktop, bool ready, ComPtr<ID3D11Texture2D>& frame);
void desktop_release(Desktop* desktop);

namespace {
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
  ComPtr<ID3D11RenderTargetView> target;
  ComPtr<ID3D11VertexShader> vertex;
  ComPtr<ID3D11PixelShader> pixel;
  ComPtr<ID3D11SamplerState> sampler;
  ComPtr<ID3D11Buffer> constants;
  HDC dc = nullptr;
  HBITMAP bitmap = nullptr;
  void* pixels = nullptr;
  bool ready = false, canSample = true;
  ComPtr<ID3D11Texture2D> gameTarget;

  ~Compositor() {
    if (dc) DeleteDC(dc);
    if (bitmap) DeleteObject(bitmap);
  }

  bool open(ID3D11Device* device, ID3D11Texture2D* output, unsigned w, unsigned h) {
    auto desc = texture_desc(w, h, D3D11_BIND_SHADER_RESOURCE);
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
        FAILED(device->CreateRenderTargetView(output, nullptr, &target)) ||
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

  bool draw(ID3D11DeviceContext* ctx, Desktop* desktop, unsigned w, unsigned h, HCURSOR cursor, int x, int y) {
    ComPtr<ID3D11ShaderResourceView> liveView;
    if (gameTarget) {
      ComPtr<ID3D11Texture2D> frame;
      if (!desktop_acquire(desktop, ready, frame)) return false;
      if (!frame) return true;
      ready = true;
      D3D11_TEXTURE2D_DESC desc{};
      frame->GetDesc(&desc);
      if (!cursor && w == desc.Width && h == desc.Height) {
        ctx->CopyResource(gameTarget.Get(), frame.Get());
        desktop_release(desktop);
        return true;
      }
      if (canSample && (desc.BindFlags & D3D11_BIND_SHADER_RESOURCE)) {
        ComPtr<ID3D11Device> device;
        ctx->GetDevice(&device);
        canSample = SUCCEEDED(device->CreateShaderResourceView(frame.Get(), nullptr, &liveView));
      }
      if (!liveView) ctx->CopyResource(source.Get(), frame.Get());
    } else if (!desktop_copy(desktop, source.Get(), ready)) return false;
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
    ID3D11ShaderResourceView* views[] = {liveView ? liveView.Get() : screenView.Get(), maskView.Get()};
    ctx->PSSetShaderResources(0, 2, views);
    ctx->OMSetRenderTargets(1, target.GetAddressOf(), nullptr);
    ctx->Draw(3, 0);
    ctx->ClearState();
    if (gameTarget) desktop_release(desktop);
    return true;
  }
};

struct NvEncoder {
  HMODULE library = nullptr;
  NV_ENCODE_API_FUNCTION_LIST api{};
  void* session = nullptr;
  NV_ENC_REGISTERED_PTR registration = nullptr;
  NV_ENC_OUTPUT_PTR bitstream = nullptr;
  unsigned width, height, frame = 0;
  ComPtr<ID3D11Device> device;
  ComPtr<ID3D11DeviceContext> context;
  ComPtr<ID3D11Texture2D> input;
  std::unique_ptr<Compositor> compositor;

  ~NvEncoder() {
    if (session) {
      if (registration) api.nvEncUnregisterResource(session, registration);
      if (bitstream) api.nvEncDestroyBitstreamBuffer(session, bitstream);
      api.nvEncDestroyEncoder(session);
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

  bool open(Desktop* desktop, unsigned w, unsigned h, unsigned fps, unsigned bitrate, bool game) {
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
    avc.entropyCodingMode = NV_ENC_H264_ENTROPY_CODING_MODE_CAVLC;
    init.encodeConfig = &config;
    if (api.nvEncInitializeEncoder(session, &init) != NV_ENC_SUCCESS) return false;

    auto desc = texture_desc(w, h, D3D11_BIND_RENDER_TARGET);
    if (FAILED(device->CreateTexture2D(&desc, nullptr, &input))) return false;
    if (local) {
      compositor = std::make_unique<Compositor>();
      if (!compositor->open(device.Get(), input.Get(), sw, sh)) compositor.reset();
      else if (game) compositor->gameTarget = input;
    }
    NV_ENC_REGISTER_RESOURCE resource{};
    resource.version = NV_ENC_REGISTER_RESOURCE_VER;
    resource.resourceType = NV_ENC_INPUT_RESOURCE_TYPE_DIRECTX;
    resource.resourceToRegister = input.Get();
    resource.width = w;
    resource.height = h;
    resource.bufferFormat = NV_ENC_BUFFER_FORMAT_ARGB;
    if (api.nvEncRegisterResource(session, &resource) != NV_ENC_SUCCESS) return false;
    registration = resource.registeredResource;
    NV_ENC_CREATE_BITSTREAM_BUFFER buffer{};
    buffer.version = NV_ENC_CREATE_BITSTREAM_BUFFER_VER;
    if (api.nvEncCreateBitstreamBuffer(session, &buffer) != NV_ENC_SUCCESS) return false;
    bitstream = buffer.bitstreamBuffer;
    return true;
  }

  bool encode(bool key, const uint8_t** bytes, unsigned* size) {
    NV_ENC_MAP_INPUT_RESOURCE map{};
    map.version = NV_ENC_MAP_INPUT_RESOURCE_VER;
    map.registeredResource = registration;
    if (api.nvEncMapInputResource(session, &map) != NV_ENC_SUCCESS) return false;
    NV_ENC_PIC_PARAMS pic{};
    pic.version = NV_ENC_PIC_PARAMS_VER;
    pic.pictureStruct = NV_ENC_PIC_STRUCT_FRAME;
    pic.inputWidth = width;
    pic.inputHeight = height;
    pic.inputBuffer = map.mappedResource;
    pic.bufferFmt = map.mappedBufferFmt;
    pic.outputBitstream = bitstream;
    pic.inputTimeStamp = frame++;
    if (key) pic.encodePicFlags = NV_ENC_PIC_FLAG_FORCEIDR | NV_ENC_PIC_FLAG_OUTPUT_SPSPPS;
    NV_ENC_LOCK_BITSTREAM lock{};
    lock.version = NV_ENC_LOCK_BITSTREAM_VER;
    lock.outputBitstream = bitstream;
    bool success = api.nvEncEncodePicture(session, &pic) == NV_ENC_SUCCESS &&
                   api.nvEncLockBitstream(session, &lock) == NV_ENC_SUCCESS;
    api.nvEncUnmapInputResource(session, map.mappedResource);
    if (!success) return false;
    *bytes = static_cast<const uint8_t*>(lock.bitstreamBufferPtr);
    *size = lock.bitstreamSizeInBytes;
    return true;
  }
};
}  // namespace

extern "C" NvEncoder* nvenc_open(Desktop* desktop, unsigned w, unsigned h, unsigned fps,
                                unsigned bitrate, bool game, bool* direct) noexcept {
  try {
    auto encoder = std::make_unique<NvEncoder>();
    if (!encoder->open(desktop, w, h, fps, bitrate, game)) return nullptr;
    *direct = encoder->compositor != nullptr;
    return encoder.release();
  } catch (const std::bad_alloc&) { return nullptr; }
}

extern "C" bool nvenc_frame(NvEncoder* enc, Desktop* desktop, const uint8_t* pixels,
                            HCURSOR cursor, int x, int y, bool key, const uint8_t** bytes, unsigned* size) {
  if (enc->compositor) {
    if (!desktop || !enc->compositor->draw(enc->context.Get(), desktop, enc->width, enc->height, cursor, x, y)) return false;
  } else {
    if (!pixels) return false;
    enc->context->UpdateSubresource(enc->input.Get(), 0, nullptr, pixels, enc->width * 4, 0);
  }
  return enc->encode(key, bytes, size);
}

extern "C" bool nvenc_unlock(NvEncoder* encoder) {
  return encoder->api.nvEncUnlockBitstream(encoder->session, encoder->bitstream) == NV_ENC_SUCCESS;
}
extern "C" void nvenc_close(NvEncoder* encoder) { delete encoder; }
