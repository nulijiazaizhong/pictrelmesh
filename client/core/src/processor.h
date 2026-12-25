#pragma once
#include <d3d11.h>
#include <wrl/client.h>

struct VideoProcessor {
  Microsoft::WRL::ComPtr<ID3D11VideoDevice> device;
  Microsoft::WRL::ComPtr<ID3D11VideoContext> context;
  Microsoft::WRL::ComPtr<ID3D11VideoProcessorEnumerator> formats;
  Microsoft::WRL::ComPtr<ID3D11VideoProcessor> processor;

  bool open(ID3D11Device* gpu, ID3D11DeviceContext* ctx, unsigned sw, unsigned sh, unsigned w, unsigned h, unsigned fps, bool decode) {
    if (FAILED(gpu->QueryInterface(IID_PPV_ARGS(&device))) || FAILED(ctx->QueryInterface(IID_PPV_ARGS(&context)))) return false;
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC desc{};
    desc.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
    desc.InputFrameRate = desc.OutputFrameRate = {fps, 1};
    desc.InputWidth = sw;
    desc.InputHeight = sh;
    desc.OutputWidth = w;
    desc.OutputHeight = h;
    desc.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
    if (FAILED(device->CreateVideoProcessorEnumerator(&desc, &formats)) ||
        FAILED(device->CreateVideoProcessor(formats.Get(), 0, &processor))) return false;
    context->VideoProcessorSetStreamAutoProcessingMode(processor.Get(), 0, FALSE);
    context->VideoProcessorSetStreamFrameFormat(processor.Get(), 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
    D3D11_VIDEO_PROCESSOR_COLOR_SPACE rgb{}, yuv{};
    rgb.Nominal_Range = 2;
    yuv.Nominal_Range = 1;
    context->VideoProcessorSetStreamColorSpace(processor.Get(), 0, decode ? &yuv : &rgb);
    context->VideoProcessorSetOutputColorSpace(processor.Get(), decode ? &rgb : &yuv);
    return true;
  }

  bool convert(ID3D11Texture2D* input, unsigned slice, unsigned sw, unsigned sh, ID3D11Texture2D* output) {
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC in{};
    in.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
    in.Texture2D.ArraySlice = slice;
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC out{};
    out.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
    Microsoft::WRL::ComPtr<ID3D11VideoProcessorInputView> source;
    Microsoft::WRL::ComPtr<ID3D11VideoProcessorOutputView> target;
    if (FAILED(device->CreateVideoProcessorInputView(input, formats.Get(), &in, &source)) ||
        FAILED(device->CreateVideoProcessorOutputView(output, formats.Get(), &out, &target))) return false;
    RECT crop{0, 0, LONG(sw), LONG(sh)};
    context->VideoProcessorSetStreamSourceRect(processor.Get(), 0, TRUE, &crop);
    D3D11_VIDEO_PROCESSOR_STREAM stream{};
    stream.Enable = TRUE;
    stream.pInputSurface = source.Get();
    return SUCCEEDED(context->VideoProcessorBlt(processor.Get(), target.Get(), 0, 1, &stream));
  }
};
