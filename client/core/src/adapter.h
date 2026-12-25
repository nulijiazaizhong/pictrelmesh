#pragma once
#include <d3d11.h>
#include <dxgi1_2.h>
#include <dxcore.h>
#include <wrl/client.h>

inline int gpu_kind(const DXGI_ADAPTER_DESC1& desc) {
  static HMODULE module = LoadLibraryExW(L"dxcore.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
  using CreateFactory = HRESULT(WINAPI*)(REFIID, void**);
  static auto create = module ? reinterpret_cast<CreateFactory>(GetProcAddress(module, "DXCoreCreateAdapterFactory")) : nullptr;
  Microsoft::WRL::ComPtr<IDXCoreAdapterFactory> factory;
  Microsoft::WRL::ComPtr<IDXCoreAdapter> adapter;
  bool integrated = false;
  if (create && SUCCEEDED(create(IID_PPV_ARGS(&factory))) &&
      SUCCEEDED(factory->GetAdapterByLuid(desc.AdapterLuid, IID_PPV_ARGS(&adapter))) &&
      SUCCEEDED(adapter->GetProperty(DXCoreAdapterProperty::IsIntegrated, &integrated)))
    return integrated ? 1 : 2;
  return desc.DedicatedVideoMemory < 1024ULL * 1024 * 1024 && desc.VendorId != 0x10de ? 1 : 2;
}

inline bool video_device(int requested, ID3D11Device** device, ID3D11DeviceContext** context, LUID& luid, int& actual) {
  Microsoft::WRL::ComPtr<IDXGIFactory1> factory;
  if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory)))) return false;
  for (UINT i = 0;; ++i) {
    Microsoft::WRL::ComPtr<IDXGIAdapter1> adapter;
    DXGI_ADAPTER_DESC1 desc{};
    if (FAILED(factory->EnumAdapters1(i, &adapter))) return false;
    if (FAILED(adapter->GetDesc1(&desc)) || (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) ||
        (desc.VendorId != 0x8086 && desc.VendorId != 0x10de && desc.VendorId != 0x1002)) continue;
    int kind = gpu_kind(desc);
    if (requested && kind != requested) continue;
    if (SUCCEEDED(D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
        nullptr, 0, D3D11_SDK_VERSION, device, nullptr, context))) {
      luid = desc.AdapterLuid;
      actual = kind;
      return true;
    }
  }
}
