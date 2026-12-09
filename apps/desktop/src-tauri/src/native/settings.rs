use std::cell::RefCell;
use std::collections::HashSet;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSBackingStoreType,
    NSBox, NSControl, NSControlStateValueOn, NSPopUpButton, NSScrollView, NSSwitch, NSView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};
use tray_core::screen_draft::{draft_dirty, move_favorite, save_payload, visible_order};
use serde_json::{Map, Value};
use tauri::{AppHandle, Emitter, Listener, Manager};
use tauri_plugin_autostart::ManagerExt;
use tray_core::storage::Store;

use super::ui;
use crate::local_views::PREFERENCES;
use crate::popover::tools::{Kind, Tools};
use crate::popover::view::{PRESET_COLORS, tag_parts};
use crate::settings::data::{self, Toggle};
use crate::settings::updates::{self, Phase, Snapshot};
use crate::settings::{cli, legacy, view};

const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 760.0;

thread_local! {
    static PANEL: RefCell<Option<OpenPanel>> = const { RefCell::new(None) };
    static APP: RefCell<Option<AppHandle>> = const { RefCell::new(None) };
    static LISTENING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct OpenPanel {
    window: Retained<NSWindow>,
    controller: Retained<Controller>,
    scroll: Retained<NSScrollView>,
}

#[derive(Clone)]
pub(crate) enum Action {
    Locale(Vec<String>),
    Grouping(Vec<String>),
    DefaultTool(Kind, Vec<String>),
    AddTool(Kind),
    EditToolMenu(Kind, Vec<String>),
    Toggle(&'static str),
    Startup,
    OpenConfig,
    Link(view::Link),
    CheckUpdates,
    RestartUpdate,
    InstallCli,
    UninstallCli,
    ReloadTools,
    Migrate,
    ExportLibrary,
    RestoreLibrary,
    SaveFavorites,
    DiscardFavorites,
    FavoriteUp(usize),
    FavoriteDown(usize),
    RemoveFavorite(String),
    EditTag(String),
    RemoveTag(String),
}

struct Model {
    actions: Vec<Action>,
    draft: Option<Draft>,
}

#[derive(Clone)]
struct Draft {
    order: Vec<String>,
    removed: HashSet<String>,
}

struct ControllerIvars {
    app: AppHandle,
    model: RefCell<Model>,
}

define_class!(
    /// Target for every control in the native settings panel.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ControllerIvars]
    struct Controller;

    impl Controller {
        #[unsafe(method(pressed:))]
        fn pressed(&self, sender: &NSControl) {
            let action = self.action(sender.tag() as usize);
            if let Some(action) = action {
                self.run(action, 0, false);
            }
        }

        #[unsafe(method(toggled:))]
        fn toggled(&self, sender: &NSSwitch) {
            let action = self.action(sender.tag() as usize);
            let on = sender.state() == NSControlStateValueOn;
            if let Some(action) = action {
                self.run(action, 0, on);
            }
        }

        #[unsafe(method(popupChanged:))]
        fn popup_changed(&self, sender: &NSPopUpButton) {
            let action = self.action(sender.tag() as usize);
            let index = sender.indexOfSelectedItem().max(0) as usize;
            if let Some(action) = action {
                let is_edit = matches!(action, Action::EditToolMenu(..));
                self.run(action, index, false);
                if is_edit {
                    sender.selectItemAtIndex(0);
                }
            }
        }
    }
);

impl Controller {
    fn new(mtm: MainThreadMarker, app: AppHandle) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ControllerIvars {
            app,
            model: RefCell::new(Model {
                actions: Vec::new(),
                draft: None,
            }),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn action(&self, index: usize) -> Option<Action> {
        self.ivars().model.borrow().actions.get(index).cloned()
    }

    fn run(&self, action: Action, selected: usize, on: bool) {
        let app = self.ivars().app.clone();
        let result: Result<(), String> = match action {
            Action::Locale(values) => values
                .get(selected)
                .cloned()
                .ok_or_else(|| "Unknown language".to_string())
                .and_then(|value| preference(&app, "locale", Value::String(value))),
            Action::Grouping(values) => values
                .get(selected)
                .cloned()
                .ok_or_else(|| "Unknown grouping".to_string())
                .and_then(|value| preference(&app, "groupingMode", Value::String(value))),
            Action::DefaultTool(kind, values) => {
                default_tool(&app, kind, values.get(selected).map(String::as_str).unwrap_or(""))
            }
            Action::Toggle(key) => preference(&app, key, Value::Bool(on)),
            Action::Startup => startup(&app, on),
            Action::FavoriteUp(index) => return self.reorder(index, true),
            Action::FavoriteDown(index) => return self.reorder(index, false),
            Action::RemoveFavorite(id) => return self.remove_favorite(id),
            Action::SaveFavorites => return self.save_favorites(),
            Action::DiscardFavorites => {
                self.ivars().model.borrow_mut().draft = None;
                rebuild(&app);
                return;
            }
            Action::OpenConfig => open_config(&app),
            Action::Link(target) => open_link(&app, &target),
            Action::CheckUpdates => check_updates(&app),
            Action::RestartUpdate => updates::restart(&app).map(|_| ()).map_err(|_| {
                view::text(
                    crate::local_views::locale(
                        app.state::<Store>()
                            .read()
                            .ok()
                            .as_ref()
                            .and_then(|config| config.get(PREFERENCES)),
                    ),
                    "updateRestartUnavailable",
                )
                .to_owned()
            }),
            Action::InstallCli => (|| {
                let store = app.state::<Store>();
                cli::install(&app, &store)?;
                crate::settings::preferences_changed(&app)
            })(),
            Action::UninstallCli => (|| {
                let store = app.state::<Store>();
                cli::uninstall(&app, &store)?;
                crate::settings::preferences_changed(&app)
            })(),
            Action::ReloadTools => (|| {
                let store = app.state::<Store>();
                crate::popover::tools::reload(&store, None)?;
                crate::settings::preferences_changed(&app)
            })(),
            Action::Migrate => (|| {
                let store = app.state::<Store>();
                if let Some(source) = legacy::read(&app) {
                    legacy::import(&store, &source)?;
                }
                let _ = app.emit_to(crate::POPOVER, "popoverDataChanged", ());
                crate::settings::preferences_changed(&app)
            })(),
            Action::ExportLibrary => match super::sheets::export_backup(&app) {
                Ok(Some(message)) => {
                    super::sheets::notice(&app, &message);
                    Ok(())
                }
                Ok(None) => return,
                Err(error) => Err(error),
            },
            Action::AddTool(kind) => {
                super::sheets::tool_editor(&app, tool_kind(kind), None);
                return;
            }
            Action::EditToolMenu(kind, commands) => {
                if let Some(command) = selected
                    .checked_sub(1)
                    .and_then(|index| commands.get(index))
                    .cloned()
                {
                    super::sheets::tool_editor(&app, tool_kind(kind), Some(command));
                }
                return;
            }
            Action::EditTag(tag) => {
                super::sheets::tag_editor(&app, &tag);
                return;
            }
            Action::RemoveTag(tag) => {
                super::sheets::confirm_remove_tag(&app, &tag);
                return;
            }
            Action::RestoreLibrary => {
                super::sheets::backup_restore(&app);
                return;
            }
        };
        if let Err(error) = result {
            super::sheets::notice(&app, &error);
        }
        rebuild(&app);
    }

    fn remove_favorite(&self, id: String) {
        let app = self.ivars().app.clone();
        let mut model = self.ivars().model.borrow_mut();
        let draft = model.draft.get_or_insert_with(|| saved_draft(&app));
        draft.removed.insert(id);
        drop(model);
        rebuild(&app);
    }

    fn reorder(&self, index: usize, up: bool) {
        let app = self.ivars().app.clone();
        let mut model = self.ivars().model.borrow_mut();
        let draft = model.draft.get_or_insert_with(|| saved_draft(&app));
        draft.order = move_favorite(&draft.order, &removed_ids(draft), index as f64, up);
        drop(model);
        rebuild(&app);
    }

    fn save_favorites(&self) {
        let app = self.ivars().app.clone();
        let draft = self.ivars().model.borrow().draft.clone();
        let Some(draft) = draft else {
            return;
        };
        let (order, removed) = save_payload(&draft.order, &removed_ids(&draft));
        let store = app.state::<Store>();
        match data::save_favorites(&store, &order, &removed) {
            Ok(()) => {
                self.ivars().model.borrow_mut().draft = None;
                if let Err(error) = crate::settings::preferences_changed(&app) {
                    super::sheets::notice(&app, &error);
                }
                rebuild(&app);
            }
            Err(error) => super::sheets::notice(&app, &error),
        }
    }
}

fn tool_kind(kind: Kind) -> crate::tool_forms::ToolKind {
    match kind {
        Kind::Editor => crate::tool_forms::ToolKind::Editor,
        Kind::Terminal => crate::tool_forms::ToolKind::Terminal,
        Kind::AiTool => crate::tool_forms::ToolKind::Ai,
    }
}

fn removed_ids(draft: &Draft) -> Vec<String> {
    draft.removed.iter().cloned().collect()
}

fn saved_draft(app: &AppHandle) -> Draft {
    let store = app.state::<Store>();
    let config = store.read().unwrap_or_default();
    let projects = data::projects(&config);
    Draft {
        order: data::favorites(projects)
            .iter()
            .filter_map(|project| project["id"].as_str().map(str::to_owned))
            .collect(),
        removed: HashSet::new(),
    }
}

fn preference(app: &AppHandle, key: &str, value: Value) -> Result<(), String> {
    let store = app.state::<Store>();
    data::set_preference(&store, key, value)?;
    crate::settings::preferences_changed(app)
}

fn startup(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let previous = app
        .autolaunch()
        .is_enabled()
        .map_err(|error| error.to_string())?;
    crate::settings::set_startup(app, enabled)?;
    if let Err(error) = preference(app, "launchOnLogin", Value::Bool(enabled)) {
        if let Err(rollback) = crate::settings::set_startup(app, previous) {
            return Err(format!(
                "{error}. Restoring startup registration failed: {rollback}"
            ));
        }
        return Err(error);
    }
    Ok(())
}

fn default_tool(app: &AppHandle, kind: Kind, command: &str) -> Result<(), String> {
    let store = app.state::<Store>();
    let config = store.read()?;
    let prefs = config.get(PREFERENCES).unwrap_or(&Value::Null);
    let value = if command.is_empty() {
        Value::Null
    } else {
        if Tools::read(&config, prefs, false)
            .option(kind, command)
            .is_none()
        {
            return Err(view::text(
                crate::local_views::locale(Some(&Value::Object(
                    config
                        .get(PREFERENCES)
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default(),
                ))),
                "customToolUnavailable",
            )
            .to_owned());
        }
        Value::String(command.to_owned())
    };
    data::set_preference(&store, kind.preference(), value)?;
    crate::settings::preferences_changed(app)
}

fn open_link(app: &AppHandle, target: &view::Link) -> Result<(), String> {
    let store = app.state::<Store>();
    let config = store.read()?;
    open::that_detached(target.url(&config, updates::configured(app)))
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn open_config(app: &AppHandle) -> Result<(), String> {
    let store = app.state::<Store>();
    let config = store.read()?;
    let prefs = config.get(PREFERENCES).unwrap_or(&Value::Null);
    if !store.path().exists() {
        store.update(|_| ())?;
    }
    if prefs[Kind::Editor.preference()]
        .as_str()
        .is_some_and(|editor| {
            let flags = tray_core::tools::custom_flags(&prefs["customEditors"], editor);
            tray_launcher::open_editor_file(store.path(), editor, flags)
        })
        || open::that_detached(store.path()).is_ok()
    {
        return Ok(());
    }
    Err(view::text(
        crate::local_views::locale(Some(prefs)),
        "openConfigFileFailed",
    )
    .into())
}

fn check_updates(app: &AppHandle) -> Result<(), String> {
    let store = app.state::<Store>();
    #[cfg(target_os = "macos")]
    if updates::configured(app) {
        updates::request_check(app);
        return Ok(());
    }
    updates::check_legacy(app, &store, None)
}

pub(crate) fn window() -> Option<Retained<NSWindow>> {
    PANEL.with_borrow(|state| {
        state
            .as_ref()
            .filter(|state| state.window.isVisible())
            .map(|state| state.window.clone())
    })
}

pub(crate) fn open(app: &AppHandle) -> Result<(), String> {
    let handle = app.clone();
    app.run_on_main_thread(move || {
        if let Err(error) = show(&handle) {
            eprintln!("Could not open the native settings panel: {error}");
        }
    })
    .map_err(|error| error.to_string())
}

pub(crate) fn refresh(app: &AppHandle) -> Result<(), String> {
    let handle = app.clone();
    app.run_on_main_thread(move || rebuild(&handle)).map_err(|error| error.to_string())
}

fn show(app: &AppHandle) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("The settings panel must open on the main thread")?;
    let already_open = PANEL.with_borrow(|state| {
        let Some(state) = state else {
            return false;
        };
        state.window.makeKeyAndOrderFront(None);
        true
    });
    if already_open {
        activate();
        rebuild(app);
        return Ok(());
    }

    let controller = Controller::new(mtm, app.clone());
    let window = build_window(mtm)?;
    let scroll = NSScrollView::new(mtm);
    ui::place(&scroll, 0.0, 0.0, WIDTH, HEIGHT);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(false);
    scroll.setBorderType(objc2_app_kit::NSBorderType::NoBorder);
    scroll.setDrawsBackground(false);
    window.setContentView(Some(&scroll));
    window.center();
    #[cfg(debug_assertions)]
    window.orderFrontRegardless();
    window.makeKeyAndOrderFront(None);
    PANEL.with_borrow_mut(|state| {
        *state = Some(OpenPanel {
            window,
            controller,
            scroll,
        });
    });
    activate();
    listen(app);
    rebuild(app);
    Ok(())
}

fn listen(app: &AppHandle) {
    if LISTENING.replace(true) {
        return;
    }
    for event in ["preferencesChanged", "appUpdateChanged"] {
        let handle = app.clone();
        app.listen(event, move |_| {
            let _ = refresh(&handle);
        });
    }
}

fn activate() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let application = NSApplication::sharedApplication(mtm);
    application.activate();
    #[allow(deprecated)]
    application.activateIgnoringOtherApps(true);
}

fn build_window(mtm: MainThreadMarker) -> Result<Retained<NSWindow>, String> {
    let size = NSSize::new(WIDTH, HEIGHT);
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), size),
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str("Settings"));
    window.setMinSize(size);
    window.setMaxSize(size);
    #[cfg(debug_assertions)]
    if let Ok(name) = std::env::var("TRAY_LINK_PREVIEW_APPEARANCE") {
        let named = unsafe {
            if name == "light" {
                NSAppearanceNameAqua
            } else {
                NSAppearanceNameDarkAqua
            }
        };
        let appearance = NSAppearance::appearanceNamed(named);
        let _: () = unsafe { msg_send![&*window, setAppearance: appearance.as_deref()] };
    }
    #[cfg(debug_assertions)]
    window.setCollectionBehavior(objc2_app_kit::NSWindowCollectionBehavior::CanJoinAllSpaces);
    Ok(window)
}

define_class!(
    /// Content container whose origin is the top-left, so the panel lays out downward.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl FlippedView {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

struct Data {
    language: &'static str,
    prefs: Map<String, Value>,
    tools: Tools,
    favorites: Vec<Fav>,
    tags: Vec<String>,
    cli: cli::Status,
    version: String,
    signed: bool,
    update: Snapshot,
    legacy: usize,
    migrated: bool,
    updater_latest: Option<String>,
    draft: Option<Draft>,
}

#[derive(Clone)]
struct Fav {
    id: String,
    name: String,
    path: String,
}

impl Data {
    fn read(app: &AppHandle, model: &Model) -> Result<Self, String> {
        let store = app.state::<Store>();
        let config = store.read()?;
        let prefs = config
            .get(PREFERENCES)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let language = crate::local_views::locale(Some(&Value::Object(prefs.clone())));
        let projects = data::projects(&config);
        let saved: Vec<Fav> = data::favorites(projects)
            .iter()
            .map(|project| Fav {
                id: project["id"].as_str().unwrap_or_default().into(),
                name: project["name"].as_str().unwrap_or_default().into(),
                path: project["path"].as_str().unwrap_or_default().into(),
            })
            .collect();
        let saved_order = saved.iter().map(|fav| fav.id.clone()).collect::<Vec<_>>();
        let mut draft = model.draft.clone();
        if let Some(active) = &draft
            && !draft_dirty(&saved_order, &active.order, &removed_ids(active))
        {
            draft = None;
        }
        let favorites = match &draft {
            Some(active) => visible_order(&active.order, &removed_ids(active))
                .iter()
                .filter_map(|id| saved.iter().find(|fav| &fav.id == id).cloned())
                .collect(),
            None => saved,
        };
        let source = legacy::read(app);
        Ok(Self {
            language,
            prefs: prefs.clone(),
            tools: Tools::read(&config, &Value::Object(prefs), false),
            favorites,
            tags: data::tags(projects, language)?
                .into_iter()
                .map(str::to_owned)
                .collect(),
            cli: cli::status(app, &config),
            version: app.package_info().version.to_string(),
            signed: updates::configured(app),
            update: updates::snapshot(app),
            legacy: legacy::count(source.as_ref()),
            migrated: config.get(legacy::MIGRATED).and_then(Value::as_bool) == Some(true),
            updater_latest: config
                .get("app-updater-state")
                .and_then(|state| state["latestVersion"].as_str())
                .map(str::to_owned),
            draft,
        })
    }

    fn t(&self, key: &str) -> String {
        view::text(self.language, key).to_owned()
    }

    fn toggle(&self, toggle: Toggle) -> bool {
        toggle.value(&Value::Object(self.prefs.clone()))
    }

    fn dirty(&self) -> bool {
        self.draft.is_some()
    }
}

fn rebuild(app: &AppHandle) {
    let Some((window, controller, scroll)) = PANEL.with_borrow(|state| {
        state.as_ref().map(|state| {
            (
                state.window.clone(),
                state.controller.clone(),
                state.scroll.clone(),
            )
        })
    }) else {
        return;
    };
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let model = controller.ivars().model.borrow();
    let data = match Data::read(app, &model) {
        Ok(data) => data,
        Err(error) => {
            drop(model);
            super::sheets::notice(app, &error);
            return;
        }
    };
    drop(model);

    let mut builder = Builder::new(mtm, &controller);
    builder.section(&data.t("general"));
    builder.begin_card();
    builder.popup_row(
        &data.t("language"),
        None,
        &[
            ("English".into(), "en".into()),
            ("Português".into(), "pt".into()),
            ("Español".into(), "es".into()),
        ],
        match data.language {
            "pt" => 1,
            "es" => 2,
            _ => 0,
        },
        Action::Locale(vec!["en".into(), "pt".into(), "es".into()]),
    );
    builder.popup_row(
        &data.t("listGrouping"),
        None,
        &[
            (data.t("groupNone"), "none".into()),
            (data.t("groupTag"), "tag".into()),
            (data.t("groupParentFolder"), "parentFolder".into()),
            (data.t("groupAlphabetical"), "alphabetical".into()),
        ],
        match data
            .prefs
            .get("groupingMode")
            .and_then(Value::as_str)
            .unwrap_or("none")
        {
            "tag" => 1,
            "parentFolder" => 2,
            "alphabetical" => 3,
            _ => 0,
        },
        Action::Grouping(vec![
            "none".into(),
            "tag".into(),
            "parentFolder".into(),
            "alphabetical".into(),
        ]),
    );
    builder.end_card();

    builder.section(&data.t("tools"));
    builder.begin_card();
    for kind in Kind::ALL {
        let mut items = vec![(data.t("systemDefault"), String::new())];
        let current = data
            .prefs
            .get(kind.preference())
            .and_then(Value::as_str)
            .unwrap_or_default();
        for tool in data.tools.list(kind) {
            items.push((tool.name.clone(), tool.command.clone()));
        }
        let selected = items
            .iter()
            .position(|(_, command)| command == current)
            .unwrap_or(0);
        let values = items.iter().map(|(_, value)| value.clone()).collect();
        let edit_label = data.t(match kind {
            Kind::Editor => "editCustomEditor",
            Kind::Terminal => "editCustomTerminal",
            Kind::AiTool => "editCustomAiTool",
        });
        let custom_tools = data
            .prefs
            .get(kind.custom_key())
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|entry| {
                        Some((
                            entry["name"].as_str()?.to_owned(),
                            entry["command"].as_str()?.to_owned(),
                        ))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        builder.choice_row(
            &data.t(kind.preference()),
            &items,
            selected,
            Action::DefaultTool(kind, values),
            Some((
                Action::AddTool(kind),
                data.t(match kind {
                    Kind::Editor => "addCustomEditor",
                    Kind::Terminal => "addCustomTerminal",
                    Kind::AiTool => "addCustomAiTool",
                }),
            )),
            &edit_label,
            kind,
            custom_tools,
        );
    }
    builder.button_row(
        &data.t("openConfigFile"),
        Some(&data.t("openConfigFileDescription")),
        &data.t("open"),
        Action::OpenConfig,
        true,
    );
    builder.end_card();

    builder.section(&data.t("behavior"));
    builder.begin_card();
    builder.switch_row(
        &data.t("openOnStartup"),
        None,
        data.prefs
            .get("launchOnLogin")
            .and_then(Value::as_bool)
            == Some(true),
        true,
        Action::Startup,
    );
    for toggle in Toggle::ALL {
        builder.switch_row(
            &data.t(toggle.label()),
            None,
            data.toggle(toggle),
            !toggle.locked(&Value::Object(data.prefs.clone())),
            Action::Toggle(toggle.key()),
        );
    }
    builder.end_card();

    if !data.favorites.is_empty() || data.dirty() {
        builder.section(&data.t("favorites"));
        builder.note_outside(&data.t("favoritesDescriptionNative"));
        builder.begin_card();
        if data.favorites.is_empty() {
            builder.note(&data.t("favoritesEmptyDraft"));
        }
        for (index, favorite) in data.favorites.iter().enumerate() {
            builder.favorite_row(
                index,
                favorite,
                data.favorites.len(),
                &data.t("removeFavorite"),
                &data.t("moveUp"),
                &data.t("moveDown"),
            );
        }
        builder.end_card();
        builder.buttons_row(&[
            (
                data.t("discardFavorites"),
                Action::DiscardFavorites,
                data.dirty(),
                false,
            ),
            (data.t("save"), Action::SaveFavorites, data.dirty(), true),
        ]);
    }

    builder.section(&data.t("manageTags"));
    builder.begin_card();
    if data.tags.is_empty() {
        builder.note(&data.t("noTagsYet"));
    }
    for tag in &data.tags {
        builder.tag_row(tag, &data.t("editTag"), &data.t("deleteTag"));
    }
    builder.end_card();

    builder.section(&data.t("cli"));
    builder.begin_card();
    let install = if data
        .prefs
        .get("hasInstalledCli")
        .and_then(Value::as_bool)
        == Some(true)
    {
        "reinstallCli"
    } else {
        "installCli"
    };
    builder.button_row(
        &format!("{} CLI", data.t(install)),
        Some(&data.t(if data.cli.installed {
            "cliInstalled"
        } else {
            "cliNotInstalled"
        })),
        &data.t(install),
        Action::InstallCli,
        data.cli.available,
    );
    builder.button_row(
        &format!("{} CLI", data.t("uninstallCli")),
        None,
        &data.t("uninstallCli"),
        Action::UninstallCli,
        data.cli.owned,
    );
    builder.end_card();

    builder.section(&data.t("updates"));
    builder.begin_card();
    builder.info_row(&data.t("currentVersion"), Some(&data.version));
    let latest = if data.signed {
        data.update
            .offered_version
            .as_deref()
            .or(data.update.ready_version.as_deref())
            .or(matches!(data.update.phase, Phase::UpToDate).then_some(data.version.as_str()))
    } else {
        data.updater_latest.as_deref()
    };
    builder.info_row(&data.t("latestVersion"), latest.or(Some("—")));
    if !data.signed {
        builder.note(&data.t("updaterUnconfigured"));
    }
    if data.signed {
        builder.switch_row(
            &data.t("checkUpdatesInBackground"),
            None,
            data.toggle(Toggle::CheckUpdatesInBackground),
            true,
            Action::Toggle(Toggle::CheckUpdatesInBackground.key()),
        );
    }
    let status = match &data.update.phase {
        Phase::Checking => Some(data.t("updateChecking")),
        Phase::Downloading => Some(data.t("updateDownloading")),
        Phase::Installing => Some(data.t("updateInstalling")),
        Phase::Failed(reason) => Some(data.t(reason.message_key())),
        Phase::UpToDate => Some(data.t("updateUpToDate")),
        Phase::Idle | Phase::Restarting => None,
    };
    if let Some(status) = status {
        builder.note(&status);
    }
    if data.signed
        && let Some(version) = &data.update.ready_version
    {
        builder.note(&data.t("updateReady").replace("{{version}}", version));
    }
    if data.signed && data.update.can_restart() {
        builder.buttons_row(&[(
            data.t("restartToUpdate"),
            Action::RestartUpdate,
            true,
            false,
        )]);
    }
    builder.buttons_row(&[
        (
            data.t("checkForUpdates"),
            Action::CheckUpdates,
            !data.update.phase.busy() || !data.signed,
            false,
        ),
        (
            data.t("viewReleaseNotes"),
            Action::Link(view::Link::LatestRelease),
            latest.is_some(),
            false,
        ),
    ]);
    builder.end_card();

    builder.section(&data.t("libraryBackup"));
    builder.begin_card();
    builder.note(&data.t("backupSettingsHint"));
    builder.buttons_row(&[
        (data.t("exportLibrary"), Action::ExportLibrary, true, false),
        (data.t("restoreLibrary"), Action::RestoreLibrary, true, false),
    ]);
    builder.end_card();

    builder.section(&data.t("advanced"));
    builder.begin_card();
    builder.button_row(
        &data.t("reloadToolList"),
        None,
        &data.t("reload"),
        Action::ReloadTools,
        true,
    );
    builder.button_row(
        &data.t("migrateLegacyData"),
        Some(&if data.legacy > 0 && !data.migrated {
            data.t("migrationPreviewFound")
                .replace("{{projects}}", &data.legacy.to_string())
        } else {
            data.t("migrationPreviewNone")
        }),
        &data.t("migrateLegacyData"),
        Action::Migrate,
        data.legacy > 0 && !data.migrated,
    );
    builder.end_card();

    let created = data.t("createdBy");
    builder.footer(&[
        ("github.com/thejoaov/tray-link", view::Link::Repository),
        (&created, view::Link::Creator),
        (&data.t("releasesLink"), view::Link::Releases),
    ]);

    let (root, actions) = builder.finish();
    let clip = scroll.contentView();
    let offset = clip.bounds().origin;
    scroll.setDocumentView(Some(&root));
    clip.scrollToPoint(offset);
    scroll.reflectScrolledClipView(&clip);
    window.setTitle(&NSString::from_str(&data.t("settings")));
    controller.ivars().model.borrow_mut().actions = actions;
}

struct Builder<'a> {
    mtm: MainThreadMarker,
    controller: &'a Controller,
    root: Retained<NSView>,
    y: f64,
    actions: Vec<Action>,
    card_top: f64,
    card: Option<Retained<NSBox>>,
    in_card: bool,
    card_rows: usize,
}

impl<'a> Builder<'a> {
    fn new(mtm: MainThreadMarker, controller: &'a Controller) -> Self {
        Self {
            mtm,
            controller,
            root: FlippedView::new(mtm).into_super(),
            y: 18.0,
            actions: Vec::new(),
            card_top: 0.0,
            card: None,
            in_card: false,
            card_rows: 0,
        }
    }

    fn width(&self) -> f64 {
        WIDTH - ui::SIDE * 2.0
    }

    fn add(&mut self, view: &NSView) {
        self.root.addSubview(view);
    }

    fn section(&mut self, title: &str) {
        let label = ui::label(self.mtm, title, 12.0, true, true);
        ui::place(&label, ui::SIDE, self.y, self.width(), 16.0);
        self.add(&label);
        self.y += 24.0;
    }

    fn note(&mut self, text: &str) {
        let label = ui::wrapping_label(self.mtm, text, 12.0, true);
        let single = !text.contains('\n') && text.chars().count() < 70;
        ui::place(
            &label,
            ui::SIDE + 16.0,
            self.y + if single { 13.0 } else { 6.0 },
            self.width() - 32.0,
            if single { 20.0 } else { 32.0 },
        );
        self.add(&label);
        self.y += if single { 40.0 } else { 38.0 };
    }

    fn note_outside(&mut self, text: &str) {
        let label = ui::wrapping_label(self.mtm, text, 12.0, true);
        ui::place(&label, ui::SIDE, self.y + 6.0, self.width(), 32.0);
        self.add(&label);
        self.y += 36.0;
    }

    fn row_separator(&mut self) {
        if self.card_rows > 0 {
            ui::separator(
                self.mtm,
                &self.root,
                ui::SIDE + 14.0,
                self.y - 0.5,
                self.width() - 28.0,
            );
        }
        self.card_rows += 1;
    }

    fn begin_card(&mut self) {
        self.card_top = self.y;
        self.card_rows = 0;
        let card = ui::card(
            self.mtm,
            NSRect::new(
                NSPoint::new(ui::SIDE, self.card_top),
                NSSize::new(self.width(), 1.0),
            ),
        );
        self.root.addSubview(&card);
        self.card = Some(card);
        self.in_card = true;
        self.y += 4.0;
    }

    fn end_card(&mut self) {
        let height = (self.y - self.card_top + 4.0).max(24.0);
        if let Some(card) = self.card.take() {
            card.setFrame(NSRect::new(
                NSPoint::new(ui::SIDE, self.card_top),
                NSSize::new(self.width(), height),
            ));
        }
        self.in_card = false;
        self.y = self.card_top + height + 18.0;
    }

    fn register(&mut self, action: Action, control: &NSControl, popup: bool, toggle: bool) {
        let index = self.actions.len();
        self.actions.push(action);
        unsafe {
            control.setTag(index as isize);
            control.setTarget(Some(self.controller));
            control.setAction(Some(if popup {
                sel!(popupChanged:)
            } else if toggle {
                sel!(toggled:)
            } else {
                sel!(pressed:)
            }));
        }
    }

    fn row_height(detail: Option<&str>) -> f64 {
        if detail.is_some() { 54.0 } else { ui::ROW }
    }

    fn row_text(&mut self, title: &str, detail: Option<&str>, top: f64, right: f64) {
        let detail = detail.filter(|value| !value.is_empty());
        let label = ui::label(self.mtm, title, 13.0, false, false);
        let y = if detail.is_some() {
            top + 9.0
        } else {
            top + (ui::ROW - 18.0) / 2.0
        };
        ui::place(&label, ui::SIDE + 16.0, y, right - ui::SIDE - 32.0, 18.0);
        self.add(&label);
        if let Some(detail) = detail {
            let small = ui::label(self.mtm, detail, 11.0, false, true);
            ui::place(
                &small,
                ui::SIDE + 16.0,
                top + 27.0,
                right - ui::SIDE - 32.0,
                15.0,
            );
            self.add(&small);
        }
    }

    fn right_edge(&self) -> f64 {
        WIDTH - ui::SIDE - 16.0
    }

    fn switch_row(
        &mut self,
        title: &str,
        detail: Option<&str>,
        on: bool,
        enabled: bool,
        action: Action,
    ) {
        self.row_separator();
        let top = self.y;
        let height = Self::row_height(detail);
        self.row_text(title, detail, top, self.right_edge() - 52.0);
        let toggle = ui::switch(self.mtm, on, enabled);
        ui::place(
            &toggle,
            self.right_edge() - 44.0,
            top + (height - ui::CONTROL_H) / 2.0,
            44.0,
            ui::CONTROL_H,
        );
        self.register(action, &toggle, false, true);
        self.add(&toggle);
        self.y += height;
    }

    fn popup_row(
        &mut self,
        title: &str,
        detail: Option<&str>,
        items: &[(String, String)],
        selected: usize,
        action: Action,
    ) {
        self.row_separator();
        let top = self.y;
        let height = Self::row_height(detail);
        let popup = ui::popup(self.mtm, items, selected);
        let width = 200.0;
        self.row_text(title, detail, top, self.right_edge() - width - 12.0);
        ui::place(
            &popup,
            self.right_edge() - width,
            top + (height - ui::CONTROL_H) / 2.0,
            width,
            ui::CONTROL_H,
        );
        self.register(action, &popup, true, false);
        self.add(&popup);
        self.y += height;
    }

    #[allow(clippy::too_many_arguments)]
    fn choice_row(
        &mut self,
        title: &str,
        items: &[(String, String)],
        selected: usize,
        action: Action,
        add: Option<(Action, String)>,
        edit_label: &str,
        kind: Kind,
        edit_tools: Vec<(String, String)>,
    ) {
        self.row_separator();
        let top = self.y;
        let height = ui::ROW;
        let add_button = add.as_ref().map(|(_, label)| {
            ui::icon_button(self.mtm, "plus", label)
        });
        let edit_popup = (!edit_tools.is_empty()).then(|| {
            let mut items = vec![("⋯".to_string(), String::new())];
            items.extend(edit_tools.iter().cloned());
            let popup = ui::popup(self.mtm, &items, 0);
            popup.setPullsDown(true);
            if let Some(image) = ui::image(self.mtm, "pencil") {
                if let Some(item) = popup.itemAtIndex(0) {
                    item.setImage(Some(&image));
                }
            }
            popup.setToolTip(Some(&NSString::from_str(edit_label)));
            let _: () = unsafe {
                msg_send![&*popup, setAccessibilityLabel: &*NSString::from_str(edit_label)]
            };
            popup
        });
        let edit_width = 36.0;
        let buttons = usize::from(add_button.is_some()) as f64;
        let popup = ui::popup(self.mtm, items, selected);
        let width = 200.0;
        let right = self.right_edge();
        let mut x = right;
        if let Some(popup) = &edit_popup {
            x -= edit_width;
            ui::place(popup, x, top + (height - ui::CONTROL_H) / 2.0, edit_width, ui::CONTROL_H);
            let commands = edit_tools.iter().map(|(_, command)| command.clone()).collect();
            self.register(Action::EditToolMenu(kind, commands), popup, true, false);
            self.add(popup);
            x -= 8.0;
        }
        if let (Some(button), Some((action, _))) = (&add_button, add) {
            x -= 26.0;
            ui::place(button, x, top + (height - 24.0) / 2.0, 24.0, 24.0);
            self.register(action, button, false, false);
            self.add(button);
        }
        let _ = buttons;
        let popup_x = x - width - 8.0;
        self.row_text(title, None, top, popup_x - 12.0);
        ui::place(
            &popup,
            popup_x,
            top + (height - ui::CONTROL_H) / 2.0,
            width,
            ui::CONTROL_H,
        );
        self.register(action, &popup, true, false);
        self.add(&popup);
        self.y += height;
    }

    fn info_row(&mut self, title: &str, value: Option<&str>) {
        self.row_separator();
        let top = self.y;
        let label = ui::label(self.mtm, title, 13.0, false, false);
        ui::place(&label, ui::SIDE + 16.0, top + (ui::ROW - 18.0) / 2.0, 300.0, 18.0);
        self.add(&label);
        let value = value.unwrap_or("—").to_owned();
        let field = ui::label(self.mtm, &value, 13.0, false, true);
        field.setAlignment(objc2_app_kit::NSTextAlignment::Right);
        let width = 220.0;
        ui::place(
            &field,
            self.right_edge() - width,
            top + (ui::ROW - 18.0) / 2.0,
            width,
            18.0,
        );
        self.add(&field);
        self.y += ui::ROW;
    }

    fn button_row(
        &mut self,
        title: &str,
        detail: Option<&str>,
        button_title: &str,
        action: Action,
        enabled: bool,
    ) {
        self.row_separator();
        let top = self.y;
        let height = Self::row_height(detail);
        let button = ui::button(self.mtm, button_title);
        let width = button.frame().size.width.max(84.0) + 20.0;
        button.setEnabled(enabled);
        self.row_text(title, detail, top, self.right_edge() - width - 12.0);
        ui::place(
            &button,
            self.right_edge() - width,
            top + (height - 32.0) / 2.0,
            width,
            32.0,
        );
        self.register(action, &button, false, false);
        self.add(&button);
        self.y += height;
    }

    fn buttons_row(&mut self, buttons: &[(String, Action, bool, bool)]) {
        let top = self.y;
        let mut x = self.right_edge();
        for (title, action, enabled, prominent) in buttons.iter().rev() {
            let button = ui::button(self.mtm, title);
            let width = button.frame().size.width.max(84.0) + 24.0;
            button.setEnabled(*enabled);
            let key = NSString::from_str(if *prominent { "\r" } else { "" });
            button.setKeyEquivalent(&key);
            x -= width;
            ui::place(&button, x, top, width, 32.0);
            self.register(action.clone(), &button, false, false);
            self.add(&button);
            x -= 8.0;
        }
        self.y += 40.0;
    }

    fn favorite_row(
        &mut self,
        index: usize,
        favorite: &Fav,
        total: usize,
        remove_label: &str,
        up_label: &str,
        down_label: &str,
    ) {
        self.row_separator();
        let top = self.y;
        let height = 56.0;
        let name = ui::label(self.mtm, &favorite.name, 13.0, true, false);
        if let Some(cell) = name.cell() {
            cell.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
        }
        ui::place(
            &name,
            ui::SIDE + 44.0,
            top + 10.0,
            self.width() - 200.0,
            18.0,
        );
        self.add(&name);
        let path = ui::label(self.mtm, &favorite.path, 11.0, false, true);
        if let Some(cell) = path.cell() {
            cell.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
        }
        ui::place(
            &path,
            ui::SIDE + 44.0,
            top + 30.0,
            self.width() - 200.0,
            15.0,
        );
        self.add(&path);
        let remove = ui::icon_button(self.mtm, "star.fill", remove_label);
        remove.setBordered(false);
        remove.setContentTintColor(Some(&objc2_app_kit::NSColor::systemOrangeColor()));
        ui::place(&remove, ui::SIDE + 14.0, top + 14.0, 24.0, 24.0);
        self.register(Action::RemoveFavorite(favorite.id.clone()), &remove, false, false);
        self.add(&remove);
        let up = ui::icon_button(self.mtm, "chevron.up", up_label);
        up.setEnabled(index > 0 && total > 1);
        ui::place(&up, self.right_edge() - 58.0, top + 16.0, 22.0, 22.0);
        self.register(Action::FavoriteUp(index), &up, false, false);
        self.add(&up);
        let down = ui::icon_button(self.mtm, "chevron.down", down_label);
        down.setEnabled(index + 1 < total);
        ui::place(&down, self.right_edge() - 32.0, top + 16.0, 22.0, 22.0);
        self.register(Action::FavoriteDown(index), &down, false, false);
        self.add(&down);
        self.y += height;
    }

    fn tag_row(&mut self, tag: &str, edit_label: &str, delete_label: &str) {
        let (name, color) = tag_parts(tag);
        self.row_separator();
        let top = self.y;
        let height = ui::ROW;
        let dot = NSView::new(self.mtm);
        ui::place(&dot, ui::SIDE + 16.0, top + 18.0, 10.0, 10.0);
        dot.setWantsLayer(true);
        if let Some(layer) = dot.layer() {
            if let Some(color) = ui::ns_color(color.unwrap_or(PRESET_COLORS[0])) {
                layer.setBackgroundColor(Some(&color.CGColor()));
            }
            layer.setCornerRadius(5.0);
        }
        self.add(&dot);
        let label = ui::label(self.mtm, name, 13.0, false, false);
        ui::place(
            &label,
            ui::SIDE + 34.0,
            top + 14.0,
            self.width() - 240.0,
            18.0,
        );
        self.add(&label);
        let remove = ui::button(self.mtm, delete_label);
        let remove_width = remove.frame().size.width.max(64.0) + 20.0;
        ui::place(&remove, self.right_edge() - remove_width, top + 7.0, remove_width, 30.0);
        self.register(Action::RemoveTag(tag.to_owned()), &remove, false, false);
        self.add(&remove);
        let edit = ui::button(self.mtm, edit_label);
        let edit_width = edit.frame().size.width.max(60.0) + 20.0;
        ui::place(
            &edit,
            self.right_edge() - remove_width - 8.0 - edit_width,
            top + 7.0,
            edit_width,
            30.0,
        );
        self.register(Action::EditTag(tag.to_owned()), &edit, false, false);
        self.add(&edit);
        self.y += height;
    }

    fn footer(&mut self, links: &[(&str, view::Link)]) {
        self.y += 6.0;
        let mut x = ui::SIDE;
        for (title, target) in links {
            let button = ui::button(self.mtm, title);
            button.setBordered(false);
            button.setContentTintColor(Some(&objc2_app_kit::NSColor::linkColor()));
            let width = button.frame().size.width + 20.0;
            ui::place(&button, x, self.y, width, 28.0);
            self.register(Action::Link(match target {
                view::Link::Repository => view::Link::Repository,
                view::Link::Creator => view::Link::Creator,
                view::Link::Releases => view::Link::Releases,
                view::Link::LatestRelease => view::Link::LatestRelease,
            }), &button, false, false);
            self.add(&button);
            x += width;
        }
        self.y += 40.0;
    }

    fn finish(mut self) -> (Retained<NSView>, Vec<Action>) {
        let height = self.y;
        ui::place(&self.root, 0.0, 0.0, WIDTH - 2.0, height);
        (self.root, std::mem::take(&mut self.actions))
    }
}
