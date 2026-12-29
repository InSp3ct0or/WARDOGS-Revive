use crate::config::Thresholds;
use crate::detector::{analyze_rois, HudMetrics};
use crate::roi::{PixelFormat, RoiBuffer, RoiId, RoiSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{Interface, HSTRING, IInspectable};
use windows::Foundation::Metadata::ApiInformation;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{HMODULE, HWND, RPC_E_CHANGED_MODE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

#[derive(Debug, Clone, Copy)]
pub struct WgcCapabilities {
    pub supported: bool,
    pub cursor_toggle: bool,
    pub border_toggle: bool,
    pub min_update_interval: bool,
}

impl WgcCapabilities {
    pub fn probe() -> Self {
        let supported = ApiInformation::IsApiContractPresentByMajor(
            &HSTRING::from("Windows.Foundation.UniversalApiContract"),
            8,
        )
        .unwrap_or(false)
            && GraphicsCaptureSession::IsSupported().unwrap_or(false);

        if !supported {
            return Self {
                supported: false,
                cursor_toggle: false,
                border_toggle: false,
                min_update_interval: false,
            };
        }

        let cls = HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureSession");
        let cursor_toggle =
            ApiInformation::IsPropertyPresent(&cls, &HSTRING::from("IsCursorCaptureEnabled"))
                .unwrap_or(false);
        let border_toggle =
            ApiInformation::IsPropertyPresent(&cls, &HSTRING::from("IsBorderRequired"))
                .unwrap_or(false);
        let min_update_interval =
            ApiInformation::IsPropertyPresent(&cls, &HSTRING::from("MinUpdateInterval"))
                .unwrap_or(false);

        Self {
            supported,
            cursor_toggle,
            border_toggle,
            min_update_interval,
        }
    }
}

pub fn init_winrt_mta() {
    unsafe {
        let hr = RoInitialize(RO_INIT_MULTITHREADED);
        // S_OK, S_FALSE (already initialized on thread), or RPC_E_CHANGED_MODE are all acceptable.
        if let Err(err) = hr {
            if err.code() != RPC_E_CHANGED_MODE {
                eprintln!("[WARN] RoInitialize returned: {err}");
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct CapturedSample {
    pub metrics: HudMetrics,
    pub frame_width: u32,
    pub frame_height: u32,
    pub arrived_at: Instant,
}

struct StagingSlot {
    width: u32,
    height: u32,
    tex: ID3D11Texture2D,
}

struct CaptureState {
    d3d_device: ID3D11Device,
    d3d_context: ID3D11DeviceContext,
    direct3d_device: IDirect3DDevice,
    frame_pool: Direct3D11CaptureFramePool,
    last_size: (i32, i32),
    last_sample: Option<Instant>,
    poll_interval_ms: Arc<AtomicU64>,
    thresholds: Thresholds,
    staging: [Option<StagingSlot>; RoiId::COUNT],
    tx: SyncSender<CapturedSample>,
}

// SAFETY: All accesses to CaptureState happen under Mutex inside FrameArrived callbacks.
unsafe impl Send for CaptureState {}

impl CaptureState {
    fn ensure_staging(&mut self, id: RoiId, w: u32, h: u32) -> windows::core::Result<ID3D11Texture2D> {
        let idx = id as usize;
        if let Some(slot) = &self.staging[idx] {
            if slot.width == w && slot.height == h {
                return Ok(slot.tex.clone());
            }
        }

        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };

        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.d3d_device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        }
        let tex = tex.expect("CreateTexture2D succeeded but returned None");
        self.staging[idx] = Some(StagingSlot {
            width: w,
            height: h,
            tex: tex.clone(),
        });
        Ok(tex)
    }

    fn sample_rois(&mut self, src_tex: &ID3D11Texture2D, fw: u32, fh: u32) -> windows::core::Result<HudMetrics> {
        // Copy each small HUD rectangle on the GPU before mapping any memory on CPU.
        let mut rects = [None; RoiId::COUNT];
        let mut textures: [Option<ID3D11Texture2D>; RoiId::COUNT] = Default::default();

        for id in RoiId::ALL {
            let Some(pr) = id.norm_rect().to_pixel_rect_anchored(fw, fh, id.anchor()) else {
                continue;
            };
            let w = pr.width();
            let h = pr.height();
            let staging = self.ensure_staging(id, w, h)?;
            let src_box = D3D11_BOX {
                left: pr.left,
                top: pr.top,
                front: 0,
                right: pr.right,
                bottom: pr.bottom,
                back: 1,
            };
            unsafe {
                self.d3d_context.CopySubresourceRegion(
                    &staging,
                    0,
                    0,
                    0,
                    0,
                    src_tex,
                    0,
                    Some(&src_box),
                );
            }
            rects[id as usize] = Some((w, h));
            textures[id as usize] = Some(staging);
        }

        // Map all 6 tiny staging textures into CPU RAM, analyze, then immediately unmap.
        let mut mapped_ptrs: [Option<(ID3D11Texture2D, D3D11_MAPPED_SUBRESOURCE, u32, u32)>;
            RoiId::COUNT] = Default::default();

        for id in RoiId::ALL {
            let i = id as usize;
            if let (Some(tex), Some((w, h))) = (textures[i].take(), rects[i]) {
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                let res = unsafe {
                    self.d3d_context
                        .Map(&tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                };
                if res.is_ok() && !mapped.pData.is_null() {
                    mapped_ptrs[i] = Some((tex, mapped, w, h));
                }
            }
        }

        let make_buf = |i: usize| -> RoiBuffer<'_> {
            match &mapped_ptrs[i] {
                Some((_, mapped, w, h)) => {
                    let pitch = mapped.RowPitch as usize;
                    let len = pitch.saturating_mul(*h as usize);
                    let slice = unsafe { std::slice::from_raw_parts(mapped.pData as *const u8, len) };
                    RoiBuffer::new(*w, *h, pitch, PixelFormat::Bgra, slice)
                }
                None => RoiBuffer::new(0, 0, 0, PixelFormat::Bgra, &[]),
            }
        };

        let metrics = {
            let set = RoiSet {
                top_vignette: make_buf(RoiId::TopVignette as usize),
                team_icons: make_buf(RoiId::TeamIcons as usize),
                damage_log_b: make_buf(RoiId::DamageLogB as usize),
                right_bottom: make_buf(RoiId::RightBottom as usize),
                revive_circle: make_buf(RoiId::ReviveCircle as usize),
                bottom_glow: make_buf(RoiId::BottomGlow as usize),
                faction_select: make_buf(RoiId::FactionSelect as usize),
            };
            analyze_rois(&set, &self.thresholds)
        };

        for slot in mapped_ptrs.into_iter().flatten() {
            unsafe {
                self.d3d_context.Unmap(&slot.0, 0);
            }
        }

        Ok(metrics)
    }
}

pub struct WgcRoiCapturer {
    item: GraphicsCaptureItem,
    frame_pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    frame_token: i64,
    closed_token: i64,
    closed_flag: Arc<Mutex<bool>>,
    rx: Receiver<CapturedSample>,
}

impl WgcRoiCapturer {
    pub fn start(
        hwnd: HWND,
        poll_interval_ms: Arc<AtomicU64>,
        thresholds: Thresholds,
        caps: WgcCapabilities,
    ) -> Result<Self, String> {
        if !caps.supported {
            return Err("Windows Graphics Capture не поддерживается этой версией ОС.".to_string());
        }

        // 1. Hardware D3D11 device with BGRA support.
        let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let mut d3d_device: Option<ID3D11Device> = None;
        let mut d3d_context: Option<ID3D11DeviceContext> = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                Some(&mut d3d_context),
            )
            .map_err(|e| format!("D3D11CreateDevice failed: {e}"))?;
        }
        let d3d_device = d3d_device.ok_or("D3D11CreateDevice returned None")?;
        let d3d_context = d3d_context.ok_or("ID3D11DeviceContext is None")?;

        // 2. Wrap DXGI device into WinRT IDirect3DDevice.
        let dxgi_device: IDXGIDevice = d3d_device
            .cast()
            .map_err(|e| format!("cast IDXGIDevice failed: {e}"))?;
        let inspectable = unsafe {
            CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)
                .map_err(|e| format!("CreateDirect3D11DeviceFromDXGIDevice failed: {e}"))?
        };
        let direct3d_device: IDirect3DDevice = inspectable
            .cast()
            .map_err(|e| format!("cast IDirect3DDevice failed: {e}"))?;

        // 3. Create GraphicsCaptureItem for target HWND.
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .map_err(|e| format!("IGraphicsCaptureItemInterop factory failed: {e}"))?;
        let item: GraphicsCaptureItem = unsafe {
            interop
                .CreateForWindow(hwnd)
                .map_err(|e| format!("CreateForWindow failed: {e}"))?
        };

        let size = item
            .Size()
            .map_err(|e| format!("item.Size() failed: {e}"))?;
        if size.Width <= 0 || size.Height <= 0 {
            return Err(format!(
                "Окно игры имеет нулевой размер ({}x{}). Не сворачивайте его через Win+D.",
                size.Width, size.Height
            ));
        }

        // 4. CreateFreeThreaded avoids DispatcherQueue & Win10 SoftwareBitmap deadlock.
        let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &direct3d_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            1,
            size,
        )
        .map_err(|e| format!("CreateFreeThreaded failed: {e}"))?;

        let session = frame_pool
            .CreateCaptureSession(&item)
            .map_err(|e| format!("CreateCaptureSession failed: {e}"))?;

        // 5. Runtime-guarded optional properties (safe on Windows 10 build 19045).
        if caps.cursor_toggle {
            let _ = session.SetIsCursorCaptureEnabled(false);
        }
        if caps.border_toggle {
            let _ = session.SetIsBorderRequired(false);
        }
        if caps.min_update_interval {
            let initial_ms = poll_interval_ms.load(Ordering::Relaxed).max(50);
            let ticks_100ns =
                (Duration::from_millis(initial_ms).as_nanos() / 100).clamp(1, i64::MAX as u128)
                    as i64;
            let _ = session.SetMinUpdateInterval(TimeSpan {
                duration: ticks_100ns,
            });
        }

        let (tx, rx) = mpsc::sync_channel::<CapturedSample>(2);
        let closed_flag = Arc::new(Mutex::new(false));
        let closed_flag_cb = Arc::clone(&closed_flag);

        let closed_token = item
            .Closed(&TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(
                move |_, _| {
                    if let Ok(mut g) = closed_flag_cb.lock() {
                        *g = true;
                    }
                    Ok(())
                },
            ))
            .map_err(|e| format!("item.Closed registration failed: {e}"))?;

        let state = Arc::new(Mutex::new(CaptureState {
            d3d_device,
            d3d_context,
            direct3d_device,
            frame_pool: frame_pool.clone(),
            last_size: (size.Width, size.Height),
            last_sample: None,
            poll_interval_ms: Arc::clone(&poll_interval_ms),
            thresholds,
            staging: Default::default(),
            tx,
        }));

        let frame_token = frame_pool
            .FrameArrived(&TypedEventHandler::<
                Direct3D11CaptureFramePool,
                IInspectable,
            >::new(move |pool_opt, _| {
                let Some(pool) = pool_opt.as_ref() else {
                    return Ok(());
                };
                let Ok(frame) = pool.TryGetNextFrame() else {
                    return Ok(());
                };

                let Ok(mut st) = state.lock() else {
                    return Ok(());
                };

                let Ok(content_size) = frame.ContentSize() else {
                    return Ok(());
                };
                if content_size.Width <= 0 || content_size.Height <= 0 {
                    return Ok(());
                }

                if (content_size.Width, content_size.Height) != st.last_size {
                    let dev = st.direct3d_device.clone();
                    let fp = st.frame_pool.clone();
                    st.last_size = (content_size.Width, content_size.Height);
                    st.staging = Default::default();
                    drop(frame);
                    let _ = fp.Recreate(
                        &dev,
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        1,
                        content_size,
                    );
                    return Ok(());
                }

                // Software throttle (keeps Win10 CPU/GPU load negligible even without MinUpdateInterval).
                let now = Instant::now();
                let current_poll =
                    Duration::from_millis(st.poll_interval_ms.load(Ordering::Relaxed).max(50));
                if let Some(prev) = st.last_sample {
                    if now.duration_since(prev) < current_poll {
                        return Ok(());
                    }
                }
                st.last_sample = Some(now);

                let Ok(surface) = frame.Surface() else {
                    return Ok(());
                };
                let Ok(access) = surface.cast::<IDirect3DDxgiInterfaceAccess>() else {
                    return Ok(());
                };
                let Ok(src_tex) = (unsafe { access.GetInterface::<ID3D11Texture2D>() }) else {
                    return Ok(());
                };

                let mut desc = D3D11_TEXTURE2D_DESC::default();
                unsafe { src_tex.GetDesc(&mut desc) };

                if let Ok(metrics) = st.sample_rois(&src_tex, desc.Width, desc.Height) {
                    let _ = st.tx.try_send(CapturedSample {
                        metrics,
                        frame_width: desc.Width,
                        frame_height: desc.Height,
                        arrived_at: now,
                    });
                }

                Ok(())
            }))
            .map_err(|e| format!("FrameArrived registration failed: {e}"))?;

        session
            .StartCapture()
            .map_err(|e| format!("StartCapture failed: {e}"))?;

        Ok(Self {
            item,
            frame_pool,
            session,
            frame_token,
            closed_token,
            closed_flag,
            rx,
        })
    }

    pub fn is_closed(&self) -> bool {
        self.closed_flag.lock().map(|g| *g).unwrap_or(true)
    }

    pub fn recv_timeout(&self, timeout: Duration) -> Option<CapturedSample> {
        self.rx.recv_timeout(timeout).ok()
    }
}

impl Drop for WgcRoiCapturer {
    fn drop(&mut self) {
        let _ = self.frame_pool.RemoveFrameArrived(self.frame_token);
        let _ = self.item.RemoveClosed(self.closed_token);
        let _ = self.session.Close();
        let _ = self.frame_pool.Close();
    }
}
