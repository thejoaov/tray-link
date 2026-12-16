use gdkwayland::{WaylandDisplay, WaylandWindow};
use gtk::{gdk, glib::translate::ToGlibPtr, prelude::Cast};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::ObjectId,
    delegate_noop,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{wl_region::WlRegion, wl_registry::WlRegistry, wl_surface::WlSurface},
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::{self as background_effect, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols_plasma::blur::client::{
    org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager,
};

pub(super) struct Blur {
    display: WaylandDisplay,
    connection: Connection,
    globals: GlobalList,
    queue: EventQueue<Capabilities>,
    capabilities: Capabilities,
    standard: Option<(u32, ExtBackgroundEffectManagerV1)>,
    plasma: Option<(u32, OrgKdeKwinBlurManager)>,
    surface: Option<SurfaceBlur>,
}

enum SurfaceBlur {
    Standard(ExtBackgroundEffectSurfaceV1),
    Plasma(OrgKdeKwinBlur),
}

impl Blur {
    pub(super) fn new(display: &WaylandDisplay) -> Option<Self> {
        let connection = Connection::from_backend(display.wl_display()?.backend().upgrade()?);
        // Use a private registry and queue. GDK continues to dispatch its own events.
        let (globals, queue) = registry_queue_init(&connection).ok()?;
        Some(Self {
            display: display.clone(),
            connection,
            globals,
            queue,
            capabilities: Capabilities::default(),
            standard: None,
            plasma: None,
            surface: None,
        })
    }

    pub(super) fn apply(&mut self, window: &gdk::Window) -> bool {
        self.set_surface(window).is_some()
    }

    fn set_surface(&mut self, window: &gdk::Window) -> Option<()> {
        let surface = self.surface_for(window.downcast_ref::<WaylandWindow>()?)?;
        self.queue.roundtrip(&mut self.capabilities).ok()?;
        let queue = self.queue.handle();
        self.surface = if let Some(name) = self.global::<ExtBackgroundEffectManagerV1>() {
            let manager = self.standard_manager(name, &queue)?;
            if !self.capabilities.blur {
                return None;
            }
            let region = self.display.wl_compositor()?.create_region(&queue, ());
            let effect = manager.get_background_effect(&surface, &queue, ());
            // The compositor clips this region to the surface, including after a resize.
            region.add(0, 0, 32768, 32768);
            effect.set_blur_region(Some(&region));
            region.destroy();
            Some(SurfaceBlur::Standard(effect))
        } else {
            let name = self.global::<OrgKdeKwinBlurManager>()?;
            if self
                .plasma
                .as_ref()
                .is_none_or(|(bound_name, _)| *bound_name != name)
            {
                self.plasma = Some((name, self.globals.registry().bind(name, 1, &queue, ())));
            }
            let effect = self.plasma.as_ref()?.1.create(&surface, &queue, ());
            // The KDE protocol uses an unset region for the whole surface.
            effect.commit();
            Some(SurfaceBlur::Plasma(effect))
        };
        let _ = self.connection.flush();
        Some(())
    }

    pub(super) fn clear_surface(&mut self) {
        // GTK can replace the wl_surface each time the popup is hidden.
        match self.surface.take() {
            Some(SurfaceBlur::Standard(effect)) => effect.destroy(),
            Some(SurfaceBlur::Plasma(effect)) => effect.release(),
            None => return,
        }
        let _ = self.connection.flush();
    }

    fn surface_for(&self, window: &WaylandWindow) -> Option<WlSurface> {
        // SAFETY: This is the GTK main thread and the mapped GDK window owns this
        // borrowed wl_surface on the same display as the registry.
        let id = unsafe {
            let surface =
                gdkwayland::ffi::gdk_wayland_window_get_wl_surface(window.to_glib_none().0);
            if surface.is_null() {
                return None;
            }
            ObjectId::from_ptr(WlSurface::interface(), surface.cast()).ok()?
        };
        WlSurface::from_id(&self.connection, id).ok()
    }

    fn global<T: Proxy>(&self) -> Option<u32> {
        self.globals.contents().with_list(|globals| {
            globals
                .iter()
                .find(|global| global.interface == T::interface().name)
                .map(|global| global.name)
        })
    }

    fn standard_manager(
        &mut self,
        name: u32,
        queue: &QueueHandle<Capabilities>,
    ) -> Option<ExtBackgroundEffectManagerV1> {
        if let Some((bound_name, manager)) = &self.standard {
            if *bound_name == name {
                return Some(manager.clone());
            }
            manager.destroy();
        }
        self.capabilities.blur = false;
        let manager: ExtBackgroundEffectManagerV1 =
            self.globals.registry().bind(name, 1, queue, ());
        self.standard = Some((name, manager.clone()));
        self.queue.roundtrip(&mut self.capabilities).ok()?;
        Some(manager)
    }
}

#[derive(Default)]
struct Capabilities {
    blur: bool,
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Capabilities {
    fn event(
        state: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        event: background_effect::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let background_effect::Event::Capabilities { flags } = event {
            state.blur = u32::from(flags) & background_effect::Capability::Blur.bits() != 0;
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Capabilities {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Capabilities: ignore WlRegion);
delegate_noop!(Capabilities: ignore ExtBackgroundEffectSurfaceV1);
delegate_noop!(Capabilities: ignore OrgKdeKwinBlurManager);
delegate_noop!(Capabilities: ignore OrgKdeKwinBlur);
