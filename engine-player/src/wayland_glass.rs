use std::sync::Arc;

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry, wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, WEnum, delegate_noop};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::{self as ext, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols_plasma::blur::client::{
    org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager,
};
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use winit::window::Window;

#[derive(Default)]
struct Registry {
    compositor_blur: bool,
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Registry {
    fn event(
        state: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        event: ext::Event,
        _: &(),
        _: &Connection,
        _: &wayland_client::QueueHandle<Self>,
    ) {
        if let ext::Event::Capabilities {
            flags: WEnum::Value(flags),
        } = event
        {
            state.compositor_blur = flags.contains(ext::Capability::Blur);
        }
    }
}
delegate_noop!(Registry: ignore ExtBackgroundEffectSurfaceV1);
delegate_noop!(Registry: ignore WlCompositor);
delegate_noop!(Registry: ignore WlRegion);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Registry {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &wayland_client::QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Registry: ignore OrgKdeKwinBlurManager);
delegate_noop!(Registry: ignore OrgKdeKwinBlur);

pub struct KwinGlass {
    active: Option<OrgKdeKwinBlur>,
    kde: Option<OrgKdeKwinBlurManager>,
    standard: Option<ExtBackgroundEffectSurfaceV1>,
    _standard_manager: Option<ExtBackgroundEffectManagerV1>,
    compositor: WlCompositor,
    state: Registry,
    region_size: Option<(i32, i32)>,
    surface: WlSurface,
    queue: EventQueue<Registry>,
    connection: Connection,
    window: Arc<Window>,
}

impl KwinGlass {
    pub fn new(window: Arc<Window>) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) = window.display_handle().ok()?.as_raw() else {
            return None;
        };
        let RawWindowHandle::Wayland(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // Winit owns both pointers. The retained window keeps them alive until the protocol objects drop.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), handle.surface.as_ptr().cast()) }
                .ok()?;
        let surface = WlSurface::from_id(&connection, id).ok()?;
        let (globals, mut queue) = registry_queue_init::<Registry>(&connection).ok()?;
        let compositor = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
        let mut state = Registry::default();
        let standard_manager: Option<ExtBackgroundEffectManagerV1> =
            globals.bind(&queue.handle(), 1..=1, ()).ok();
        let kde = if standard_manager.is_none() {
            globals.bind(&queue.handle(), 1..=1, ()).ok()
        } else {
            None
        };
        if standard_manager.is_none() && kde.is_none() {
            return None;
        }
        if standard_manager.is_some() {
            queue.roundtrip(&mut state).ok()?;
        }
        let standard = standard_manager
            .as_ref()
            .map(|manager| manager.get_background_effect(&surface, &queue.handle(), ()));
        Some(Self {
            active: None,
            kde,
            standard,
            _standard_manager: standard_manager,
            compositor,
            state,
            region_size: None,
            surface,
            queue,
            connection,
            window: window,
        })
    }

    pub fn refresh(&mut self) {
        let _ = self.queue.dispatch_pending(&mut self.state);
    }

    pub fn supported(&self) -> bool {
        self.kde.is_some() || self.state.compositor_blur
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        let size = self
            .window
            .inner_size()
            .to_logical::<f64>(self.window.scale_factor());
        let size = enabled.then(|| {
            (
                size.width.ceil().max(1.0) as i32,
                size.height.ceil().max(1.0) as i32,
            )
        });
        if self.region_size == size {
            return;
        }
        let region = size.map(|(w, h)| {
            let region = self.compositor.create_region(&self.queue.handle(), ());
            region.add(0, 0, w, h);
            region
        });
        if let Some(effect) = &self.standard {
            effect.set_blur_region(region.as_ref());
        } else if let Some(manager) = &self.kde {
            if let Some(region) = &region {
                let blur = self
                    .active
                    .get_or_insert_with(|| manager.create(&self.surface, &self.queue.handle(), ()));
                blur.set_region(Some(region));
                blur.commit();
            } else if let Some(blur) = self.active.take() {
                manager.unset(&self.surface);
                blur.release();
            }
        }
        if let Some(region) = region {
            region.destroy();
        }
        self.region_size = size;
        // The renderer owns commits on the window's surface.
        let _ = self.connection.flush();
    }
}

impl Drop for KwinGlass {
    fn drop(&mut self) {
        self.set_enabled(false);
        if let Some(effect) = self.standard.take() {
            effect.destroy();
            let _ = self.connection.flush();
        }
    }
}
