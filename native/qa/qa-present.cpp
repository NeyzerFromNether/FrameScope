// Owned graphics-only QA sample; small non-activating window, no input hooks.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d11.h>
#include <stdio.h>
#include <chrono>
#include <thread>
#pragma comment(lib,"d3d11.lib")
static LRESULT CALLBACK wndproc(HWND h,UINT m,WPARAM w,LPARAM l) {
 if(m==WM_DESTROY){PostQuitMessage(0);return 0;}
 return DefWindowProcW(h,m,w,l);
}
template<class T> void release(T*& obj){if(obj){obj->Release(); obj=nullptr;}}
int main() {
 SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
 const HINSTANCE hinst=GetModuleHandleW(nullptr);
 WNDCLASSEXW wc={sizeof(wc)}; wc.lpfnWndProc=wndproc; wc.hInstance=hinst; wc.lpszClassName=L"FrameScopeOwnedQAWindow";
 if(!RegisterClassExW(&wc)){fprintf(stderr,"RegisterClass failed: %lu\n",GetLastError());return 2;}
 RECT work; SystemParametersInfoW(SPI_GETWORKAREA,0,&work,0);
 HWND hwnd=CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW,wc.lpszClassName,L"FrameScope QA",WS_POPUP,
  work.right-70,work.bottom-45,64,32,nullptr,nullptr,hinst,nullptr);
 if(!hwnd){fprintf(stderr,"CreateWindow failed: %lu\n",GetLastError());return 3;}
 DXGI_SWAP_CHAIN_DESC sc={}; sc.BufferCount=2;sc.BufferDesc.Width=64;sc.BufferDesc.Height=32;
 sc.BufferDesc.Format=DXGI_FORMAT_R8G8B8A8_UNORM;sc.BufferUsage=DXGI_USAGE_RENDER_TARGET_OUTPUT;
 sc.OutputWindow=hwnd;sc.SampleDesc.Count=1;sc.Windowed=TRUE;sc.SwapEffect=DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
 IDXGISwapChain* chain=nullptr; ID3D11Device* dev=nullptr; ID3D11DeviceContext* ctx=nullptr;
 HRESULT hr=D3D11CreateDeviceAndSwapChain(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,0,nullptr,0,D3D11_SDK_VERSION,&sc,&chain,&dev,nullptr,&ctx);
 if(FAILED(hr)){fprintf(stderr,"D3D11CreateDeviceAndSwapChain: 0x%08lX\n",(unsigned long)hr);DestroyWindow(hwnd);return 4;}
 ID3D11Texture2D* back=nullptr;ID3D11RenderTargetView* target=nullptr;
 hr=chain->GetBuffer(0,__uuidof(ID3D11Texture2D),(void**)&back);
 if(SUCCEEDED(hr))hr=dev->CreateRenderTargetView(back,nullptr,&target);
 release(back);
 if(FAILED(hr)){fprintf(stderr,"Backbuffer: 0x%08lX\n",(unsigned long)hr);release(ctx);release(dev);release(chain);DestroyWindow(hwnd);return 5;}
 ShowWindow(hwnd,SW_SHOWNOACTIVATE);
 using Clock=std::chrono::steady_clock;
 const auto end=Clock::now()+std::chrono::seconds(24);
 auto next=Clock::now(); unsigned count=0; bool done=false;
 MSG msg;
 while(!done&&Clock::now()<end){
  while(PeekMessageW(&msg,nullptr,0,0,PM_REMOVE)){if(msg.message==WM_QUIT){done=true;break;} TranslateMessage(&msg);DispatchMessageW(&msg);}
  if(done)break;
  const float color[]={0.10f+0.07f*float(count%120)/120.f,0.11f,0.14f,1.f};
  ctx->ClearRenderTargetView(target,color);
  hr=chain->Present(1,0); if(FAILED(hr)){fprintf(stderr,"Present: 0x%08lX\n",(unsigned long)hr);break;}
  count++;next+=std::chrono::milliseconds(17);std::this_thread::sleep_until(next);
 }
 release(target);release(ctx);release(dev);release(chain);DestroyWindow(hwnd);
 printf("Owned sample presented %u frames\n",count);
 return FAILED(hr)?6:0;
}
