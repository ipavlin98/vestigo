use super::{Shape, set_attribute};
use anyhow::{Context, Result};
use std::cell::OnceCell;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{
    IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
};
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Core::CompositorController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionEffectBrush, CompositionEffectFactory, CompositionEffectSourceParameter, CompositionGeometricClip,
    CompositionPath, Compositor, SpriteVisual,
};
use windows::UI::ViewManagement::UISettings;
use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_SIZE_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1CreateFactory, ID2D1Factory, ID2D1Geometry, ID2D1GeometrySink,
};
use windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT, IGeometrySource2DInterop,
    IGeometrySource2DInterop_Impl, IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindowVisible, RegisterClassW, SW_HIDE, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SetWindowPos, ShowWindow, WINDOW_EX_STYLE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, GUID, HSTRING, Interface, PCWSTR, Ref, h, w};
use windows_collections::IIterable;
use windows_core::implement;
use windows_numerics::Vector2;

const CLASS: PCWSTR = w!("Vestigo.backdrop");
const FULL: Vector2 = Vector2 { X: 1.0, Y: 1.0 };
const BATTERY_SAVER: u8 = 1;
const RADIUS_PROPERTY: &HSTRING = h!("Blur.Radius");
const BEHIND: &HSTRING = h!("behind");
const EDGE_REPEATS: u32 = 1;
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Outline {
    pub(crate) edges: [f32; 4],
    pub(crate) radii: [f32; 4],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frost {
    pub(crate) outline: Outline,
    pub(crate) radius: f32,
    pub(crate) level: f32,
}

pub(super) struct Backdrop {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    visual: SpriteVisual,
    brush: CompositionEffectBrush,
    clip: CompositionGeometricClip,
    outline: Option<Outline>,
    radius: f32,
    level: f32,
}

struct Composer {
    control: CompositorController,
    compositor: Compositor,
    shapes: ID2D1Factory,
    look: UISettings,
    blur: CompositionEffectFactory,
    _queue: Option<DispatcherQueueController>,
}

thread_local! {
    static COMPOSER: OnceCell<Option<Composer>> = const { OnceCell::new() };
}

fn with_composer<T>(act: impl FnOnce(&Composer) -> Result<T>) -> Option<Result<T>> {
    COMPOSER.with(|cell| {
        let composer = cell.get_or_init(|| {
            Composer::new().inspect_err(|error| log::warn!("Windows can't blur behind windows: {error:#}")).ok()
        });
        composer.as_ref().map(act)
    })
}

impl Composer {
    fn new() -> Result<Self> {
        let options = DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().context("keeping COM for the compositor")?;
        let queue = unsafe { CreateDispatcherQueueController(options) }
            .inspect_err(|error| log::debug!("The interface thread keeps its dispatcher queue: {error}"))
            .ok();
        let control = CompositorController::new().context("creating the compositor")?;
        let compositor = control.Compositor().context("reading the compositor")?;
        let shapes = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.context("Direct2D")?;
        let look = UISettings::new().context("reading the transparency setting")?;
        let blur = || -> windows::core::Result<_> {
            let source: IGraphicsEffectSource = CompositionEffectSourceParameter::Create(BEHIND)?.cast()?;
            let effect: IGraphicsEffect = Blur(source).into();
            compositor.CreateEffectFactoryWithProperties(&effect, &IIterable::from(vec![RADIUS_PROPERTY.clone()]))
        };
        let blur = blur().context("creating the blur effect")?;
        Ok(Self { control, compositor, shapes, look, blur, _queue: queue })
    }

    fn allowed(&self) -> bool {
        let mut power = SYSTEM_POWER_STATUS::default();
        let saving = unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.SystemStatusFlag == BATTERY_SAVER;
        !saving && self.look.AdvancedEffectsEnabled().unwrap_or(true)
    }

    fn path(&self, outline: Outline) -> windows::core::Result<CompositionPath> {
        let Outline { edges: [left, top, right, bottom], radii: [top_left, top_right, bottom_right, bottom_left] } =
            outline;
        let at = |x: f32, y: f32| Vector2 { X: x, Y: y };
        let corner = |sink: &ID2D1GeometrySink, from: Vector2, radius: f32, to: Vector2| unsafe {
            sink.AddLine(from);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: to,
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        };
        unsafe {
            let shape = self.shapes.CreatePathGeometry()?;
            let sink = shape.Open()?;
            sink.BeginFigure(at(left + top_left, top), D2D1_FIGURE_BEGIN_FILLED);
            corner(&sink, at(right - top_right, top), top_right, at(right, top + top_right));
            corner(&sink, at(right, bottom - bottom_right), bottom_right, at(right - bottom_right, bottom));
            corner(&sink, at(left + bottom_left, bottom), bottom_left, at(left, bottom - bottom_left));
            corner(&sink, at(left, top + top_left), top_left, at(left + top_left, top));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            let source: IGeometrySource2D = Geometry(shape.cast()?).into();
            CompositionPath::Create(&source)
        }
    }
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Blur(IGraphicsEffectSource);

impl IGraphicsEffectSource_Impl for Blur_Impl {}

impl IGraphicsEffect_Impl for Blur_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok("Blur".into())
    }

    fn SetName(&self, _: &HSTRING) -> windows::core::Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for Blur_Impl {
    fn GetEffectId(&self) -> windows::core::Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> windows::core::Result<()> {
        if unsafe { name.to_string() }.ok().as_deref() != Some("Radius") || index.is_null() || mapping.is_null() {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }

    fn GetPropertyCount(&self) -> windows::core::Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> windows::core::Result<IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingle(0.0)?.cast(),
            1 => PropertyValue::CreateUInt32(0)?.cast(),
            2 => PropertyValue::CreateUInt32(EDGE_REPEATS)?.cast(),
            _ => Err(E_INVALIDARG.into()),
        }
    }

    fn GetSource(&self, _: u32) -> windows::core::Result<IGraphicsEffectSource> {
        Ok(self.0.clone())
    }

    fn GetSourceCount(&self) -> windows::core::Result<u32> {
        Ok(1)
    }
}

#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Geometry(ID2D1Geometry);

impl IGeometrySource2D_Impl for Geometry_Impl {}

impl IGeometrySource2DInterop_Impl for Geometry_Impl {
    fn GetGeometry(&self) -> windows::core::Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }

    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> windows::core::Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}

impl Backdrop {
    fn create(extra: WINDOW_EX_STYLE, composer: &Composer) -> Result<Self> {
        let instance: HINSTANCE = unsafe { GetModuleHandleW(None) }.context("reading the module handle")?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(backdrop_proc),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        unsafe { RegisterClassW(&class) };
        let style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP | extra;
        let hwnd =
            unsafe { CreateWindowExW(style, CLASS, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None) }
                .context("creating the blur window")?;
        unsafe { set_attribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &BOOL::from(true)) };
        let fill = || -> windows::core::Result<_> {
            let compositor = &composer.compositor;
            let interop: ICompositorDesktopInterop = compositor.cast()?;
            let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, false) }?;
            let visual = compositor.CreateSpriteVisual()?;
            let clip = compositor.CreateGeometricClip()?;
            visual.SetRelativeSizeAdjustment(FULL)?;
            let brush = composer.blur.CreateBrush()?;
            brush.SetSourceParameter(BEHIND, &compositor.CreateBackdropBrush()?)?;
            visual.SetBrush(&brush)?;
            visual.SetClip(&clip)?;
            target.SetRoot(&visual)?;
            Ok((target, visual, brush, clip))
        };
        match fill() {
            Ok((_target, visual, brush, clip)) => {
                Ok(Self { hwnd, _target, visual, brush, clip, outline: None, radius: 0.0, level: 1.0 })
            }
            Err(error) => {
                let _ = unsafe { DestroyWindow(hwnd) };
                Err(error).context("filling the blur window")
            }
        }
    }

    pub(super) fn ensure<'a>(slot: &'a mut Option<Self>, extra: WINDOW_EX_STYLE, what: &str) -> Option<&'a mut Self> {
        if slot.is_none() {
            match with_composer(|composer| Self::create(extra, composer))? {
                Ok(created) => *slot = Some(created),
                Err(error) => {
                    log::warn!("The {what} can't blur: {error:#}");
                    return None;
                }
            }
        }
        slot.as_mut()
    }
    pub(super) fn place(&mut self, owner: HWND, frame: RECT, shape: Shape, radius: f32, level: f32) {
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let outline =
            Outline { edges: [0.0, 0.0, width as f32, height as f32], radii: shape.radii.map(|radius| radius as f32) };
        self.lay(owner, frame, Frost { outline, radius, level }, unsafe { IsWindowVisible(owner) }.as_bool());
    }

    pub(super) fn lay(&mut self, above: HWND, frame: RECT, frost: Frost, show: bool) {
        if !with_composer(|composer| Ok(composer.allowed())).is_some_and(|allowed| allowed.unwrap_or(false)) {
            self.hide();
            return;
        }
        self.fill(frost);
        let flags = if show { SWP_NOACTIVATE | SWP_SHOWWINDOW } else { SWP_NOACTIVATE };
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(above), frame.left, frame.top, width, height, flags);
        }
    }

    pub(super) fn fill(&mut self, Frost { outline, radius, level }: Frost) {
        if (self.outline, self.radius, self.level) == (Some(outline), radius, level) {
            return;
        }
        let changed = with_composer(|composer| {
            if self.outline != Some(outline) {
                let shape = composer.compositor.CreatePathGeometryWithPath(&composer.path(outline)?)?;
                self.clip.SetGeometry(&shape)?;
            }
            self.brush.Properties()?.InsertScalar(RADIUS_PROPERTY, radius)?;
            self.visual.SetOpacity(level)?;
            composer.control.Commit()?;
            Ok(())
        });
        match changed {
            Some(Ok(())) => (self.outline, self.radius, self.level) = (Some(outline), radius, level),
            Some(Err(error)) => log::warn!("Couldn't shape the blur: {error:#}"),
            None => {}
        }
    }

    pub(super) fn fade(&mut self, level: f32) {
        if let Some(outline) = self.outline {
            self.fill(Frost { outline, radius: self.radius, level });
        }
    }

    pub(super) fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn backdrop_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}
