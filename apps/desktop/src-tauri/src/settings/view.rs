use std::sync::LazyLock;

#[cfg(any(target_os = "linux", test))]
use maud::{Markup, html};
use serde::Deserialize;
#[cfg(any(target_os = "linux", test))]
use serde::Serialize;
use serde_json::{Map, Value};

#[cfg(any(target_os = "linux", test))]
use super::{
    cli,
    data::{self, Toggle},
    updates::{Phase, Snapshot},
};
#[cfg(any(target_os = "linux", test))]
use crate::{
    local_views::{PREFERENCES, locale},
    popover::{
        tools::{Kind, Tools},
        view::{PRESET_COLORS, icon, tag_parts},
    },
};

static TRANSLATIONS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../translations/desktop-settings.json"))
        .expect("desktop settings translations must be valid JSON")
});

#[cfg(any(target_os = "linux", test))]
const GROUPS: [(&str, &str); 4] = [
    ("none", "groupNone"),
    ("tag", "groupTag"),
    ("parentFolder", "groupParentFolder"),
    ("alphabetical", "groupAlphabetical"),
];

const REPOSITORY: &str = "https://github.com/thejoaov/tray-link";
const RELEASES: &str = "https://github.com/thejoaov/tray-link/releases";
const LATEST_RELEASE: &str = "https://github.com/thejoaov/tray-link/releases/latest";
const CREATOR: &str = "https://github.com/thejoaov";

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Link {
    Repository,
    Creator,
    Releases,
    LatestRelease,
}

impl Link {
    pub fn url<'a>(&self, config: &'a Map<String, Value>, signed_updates: bool) -> &'a str {
        match self {
            Self::Repository => REPOSITORY,
            Self::Creator => CREATOR,
            Self::Releases => RELEASES,
            Self::LatestRelease if signed_updates => LATEST_RELEASE,
            Self::LatestRelease => release_page(config).unwrap_or(RELEASES),
        }
    }
}

fn release_page(config: &Map<String, Value>) -> Option<&str> {
    config.get("app-updater-state")?["releasePageUrl"]
        .as_str()
        .filter(|url| url.starts_with("https://github.com/thejoaov/tray-link/releases/"))
}

pub fn text(language: &str, key: &str) -> &'static str {
    TRANSLATIONS[language][key]
        .as_str()
        .unwrap_or_else(|| crate::popover::view::text(language, key))
}

#[derive(Clone, Copy)]
pub(crate) enum Page {
    General,
    Tools,
    Favorites,
    Tags,
    Cli,
    Updates,
    Backup,
    Advanced,
}

impl Page {
    #[cfg(any(target_os = "linux", test))]
    const ALL: [Self; 8] = [
        Self::General,
        Self::Tools,
        Self::Favorites,
        Self::Tags,
        Self::Cli,
        Self::Updates,
        Self::Backup,
        Self::Advanced,
    ];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Tools => "tools",
            Self::Favorites => "favorites",
            Self::Tags => "tags",
            Self::Cli => "cli",
            Self::Updates => "updates",
            Self::Backup => "backup",
            Self::Advanced => "advanced",
        }
    }

    pub(crate) fn title(self, language: &str) -> &'static str {
        let key = match self {
            Self::Tags => "manageTags",
            Self::Backup => "libraryBackup",
            _ => self.id(),
        };
        text(language, key)
    }

    #[cfg(any(target_os = "linux", test))]
    fn glyph(self) -> &'static str {
        match self {
            Self::General => "list-outline",
            Self::Tools => "code-slash-outline",
            Self::Favorites => "star-outline",
            Self::Tags => "pricetag-outline",
            Self::Cli => "terminal-outline",
            Self::Updates => "refresh",
            Self::Backup => "save-outline",
            Self::Advanced => "swap-vertical-outline",
        }
    }
}

#[cfg(any(target_os = "linux", test))]
#[derive(Serialize)]
pub struct Fragment {
    pub language: &'static str,
    pub title: &'static str,
    pub navigation: String,
    pub content: String,
}

#[allow(dead_code)]
#[cfg(any(target_os = "linux", test))]
pub fn shell() -> Markup {
    html! {
        main id="settings" {
            div id="settings-navigation" role="tablist" aria-orientation="vertical" {}
            div id="settings-content" {
                div id="settings-pages" {}
                p id="status" role="alert" hidden {}
            }
        }
    }
}

#[cfg(any(target_os = "linux", test))]
pub fn render(
    config: &Map<String, Value>,
    legacy_count: usize,
    cli_status: cli::Status,
    current_version: &str,
    signed_updates: bool,
    update: &Snapshot,
) -> Result<Fragment, String> {
    let prefs = config.get(PREFERENCES).unwrap_or(&Value::Null);
    let language = locale(Some(prefs));
    let t = |key: &str| text(language, key);
    let tools = Tools::read(config, prefs, false);
    let projects = data::projects(config);
    let favorites = data::favorites(projects);
    let can_reorder = favorites.len() > 1;
    let tags = data::tags(projects, language)?;
    let group = prefs["groupingMode"].as_str().unwrap_or("none");
    let migrated = config.get(super::legacy::MIGRATED).and_then(Value::as_bool) == Some(true);
    let navigation = html! {
        @for page in Page::ALL {
            @let id = page.id();
            @let active = id == "general";
            button type="button" role="tab" data-page=(id) id=(format!("settings-tab-{id}"))
                aria-controls=(format!("settings-page-{id}"))
                aria-selected=(if active { "true" } else { "false" }) tabindex=(if active { "0" } else { "-1" }) {
                (icon(page.glyph())) span { (page.title(language)) }
            }
        }
    };
    let content = html! {
        (panel(Page::General, language, html! {
            h2 { (t("startupAndLanguage")) }
            div class="card" {
                label class="row" {
                    span { (t("language")) }
                    select data-select="locale" {
                        @for (value, label) in [
                            ("en", "🇺🇸 English"), ("pt", "🇧🇷 Português"), ("es", "🇪🇸 Español"),
                        ] {
                            option value=(value) selected[value == language] { (label) }
                        }
                    }
                }
                label class="row" {
                    span { (t("openOnStartup")) }
                    input type="checkbox" role="switch" class="switch" data-startup
                        checked[prefs["launchOnLogin"].as_bool() == Some(true)];
                }
            }
            h2 { (t("projectList")) }
            div class="card" {
                label class="row" {
                    span { (t("listGrouping")) }
                    select data-select="grouping" {
                        @for (value, label) in GROUPS {
                            option value=(value) selected[value == group] { (t(label)) }
                        }
                    }
                }
                (toggle_rows(&Toggle::PROJECT_LIST, prefs, t))
            }
            h2 { (t("projectDeletion")) }
            div class="card" {
                (toggle_rows(&Toggle::DELETION, prefs, t))
            }
        }))
        (panel(Page::Tools, language, html! {
            @for kind in Kind::ALL {
                h2 {
                    (t(match kind {
                        Kind::Editor => "editorTools",
                        Kind::Terminal => "terminalTools",
                        Kind::AiTool => "aiTools",
                    }))
                }
                div class="card" { (tool_row(language, kind, prefs, &tools)) }
            }
        }))
        (panel(Page::Favorites, language, html! {
            @if favorites.is_empty() {
                div class="card" { p class="row muted" { (t("noFavoritesYet")) } }
            } @else {
                @if can_reorder { p class="description" { (t("favoritesDragHint")) } }
                div class="card" id="favorites" {
                    @for (index, project) in favorites.into_iter().enumerate() {
                        @let name = project["name"].as_str().unwrap_or_default();
                        div class="row favorite" data-id=(project["id"].as_str().unwrap_or_default()) {
                            div class="item-text" {
                                strong title=(name) { span class="rank" { (index + 1) } ". " (name) }
                                small title=(project["path"].as_str().unwrap_or_default()) {
                                    (project["path"].as_str().unwrap_or_default())
                                }
                            }
                            div class="controls" {
                                button type="button" class="remove-favorite" data-action="removeFavorite"
                                    aria-label=(t("removeFavoriteName").replace("{{name}}", name))
                                    title=(t("removeFavorite")) { (icon("star")) }
                                button type="button" class="handle"
                                    aria-label=(t("moveFavoriteName").replace("{{name}}", name))
                                    aria-keyshortcuts="ArrowUp ArrowDown"
                                    title=(t("moveFavorite")) hidden[!can_reorder] { (icon("reorder-three-outline")) }
                            }
                        }
                    }
                }
                div class="card" data-favorites-empty hidden {
                    p class="row muted" { (t("favoritesEmptyDraft")) }
                }
                div class="controls favorite-actions" {
                    button class="primary save-favorites" type="button" data-action="saveFavorites" disabled {
                        (icon("save-outline")) (t("save"))
                    }
                    button type="button" data-action="discardFavorites" disabled { (t("discardFavorites")) }
                }
            }
        }))
        (panel(Page::Tags, language, html! {
            div class="card" {
                @if tags.is_empty() {
                    p class="row muted" { (t("noTagsYet")) }
                }
                @for tag in &tags {
                    (tag_row(language, tag, &tags))
                }
            }
        }))
        (panel(Page::Cli, language, cli_section(language, cli_status)))
        (panel(Page::Updates, language, updates_section(language, config, current_version, signed_updates, update)))
        (panel(Page::Backup, language, html! {
            div class="card" {
                div class="row" {
                    span class="item-text" { (t("exportLibrary")) small { (t("backupExportDetail")) } }
                    button type="button" data-action="exportLibrary" { (t("exportAction")) }
                }
                div class="row" {
                    span class="item-text" { (t("restoreLibrary")) small { (t("backupRestoreDetail")) } }
                    button type="button" data-action="restoreLibrary" { (t("restoreAction")) }
                }
            }
        }))
        (panel(Page::Advanced, language, html! {
            div class="card" {
                div class="row config-row" {
                    span class="item-text" {
                        (t("openConfigFile"))
                        small { (t("openConfigFileDescription")) }
                    }
                    button type="button" data-action="openConfig" { (icon("document-text-outline")) (t("openConfigFile")) }
                }
                div class="row" {
                    span { (t("reloadToolList")) }
                    button type="button" data-action="reloadTools" { (icon("refresh")) (t("reload")) }
                }
                div class="row" {
                    span class="item-text" {
                        (t("migrateLegacyData"))
                        small {
                            @if legacy_count > 0 && !migrated {
                                (t("migrationPreviewFound").replace("{{projects}}", &legacy_count.to_string()))
                            } @else {
                                (t("migrationPreviewNone"))
                            }
                        }
                    }
                    button type="button" data-action="migrate" disabled[migrated] {
                        (icon("download-outline")) (t("migrateLegacyData"))
                    }
                }
            }
            footer {
                button class="footer-link" type="button" data-action="openLink" data-target="repository" {
                    "github.com/thejoaov/tray-link"
                }
                button class="footer-subtle" type="button" data-action="openLink" data-target="creator" {
                    (t("createdBy"))
                }
                button class="release" type="button" data-action="openLink" data-target="releases" {
                    (icon("rocket-outline")) (t("releasesLink"))
                }
            }
        }))
    };
    Ok(Fragment {
        language,
        title: t("settings"),
        navigation: navigation.into_string(),
        content: content.into_string(),
    })
}

#[cfg(any(target_os = "linux", test))]
fn panel(page: Page, language: &str, content: Markup) -> Markup {
    let id = page.id();
    html! {
        section id=(format!("settings-page-{id}")) data-page-panel=(id) role="tabpanel"
            aria-labelledby=(format!("settings-tab-{id}")) tabindex="0" hidden[id != "general"] {
            h1 { (page.title(language)) }
            (content)
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn toggle_rows(settings: &[Toggle], prefs: &Value, t: impl Fn(&str) -> &'static str) -> Markup {
    html! {
        @for &toggle in settings {
            label class="row" {
                span { (t(toggle.label())) }
                input type="checkbox" role="switch" data-toggle=(toggle.key()) class="switch"
                    checked[toggle.value(prefs)] disabled[toggle.locked(prefs)];
            }
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn cli_section(language: &str, status: cli::Status) -> Markup {
    let t = |key| text(language, key);
    let install = if status.owned {
        "reinstallCli"
    } else {
        "installCli"
    };
    html! {
        div class="card" {
            div class="row" {
                span class="item-text" {
                    "tlink"
                    small { (t(status.description_key())) }
                }
                button type="button" data-action="installCli" disabled[!status.available] { (icon("terminal-outline")) (t(install)) }
            }
            div class="row" {
                span { (t("uninstallCli")) " CLI" }
                button type="button" data-action="uninstallCli" disabled[!status.owned] { (icon("trash-outline")) (t("uninstallCli")) }
            }
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn updates_section(
    language: &str,
    config: &Map<String, Value>,
    current_version: &str,
    signed: bool,
    update: &Snapshot,
) -> Markup {
    let t = |key| text(language, key);
    let updater = config.get("app-updater-state").unwrap_or(&Value::Null);
    let supported = cfg!(any(target_os = "macos", windows));
    let ready = update.ready_version.as_deref().filter(|_| signed);
    let latest = if signed {
        update
            .offered_version
            .as_deref()
            .or(ready)
            .or(matches!(update.phase, Phase::UpToDate).then_some(current_version))
    } else {
        updater["latestVersion"].as_str()
    };
    let periodic = Toggle::CheckUpdatesInBackground;
    let prefs = config.get(PREFERENCES).unwrap_or(&Value::Null);
    html! {
        div id="updates" class="card" {
            div class="row" {
                span class="item-text" {
                    (t("currentVersion"))
                    small { (current_version) }
                }
            }
            div class="row" {
                span class="item-text" {
                    (t("latestVersion"))
                    small data-update-version { (latest.unwrap_or("—")) }
                }
                button type="button" data-action="openLink" data-target="latestRelease" {
                    (icon("open-outline")) (t("viewReleaseNotes"))
                }
            }
            @if signed {
                label class="row" {
                    span { (t(periodic.label())) }
                    input type="checkbox" role="switch" data-toggle=(periodic.key()) class="switch" checked[periodic.value(prefs)];
                }
            }
            div class="row update-actions" {
                div class="item-text" role="status" {
                    @if let Some(version) = ready {
                        strong { (t("updateReady").replace("{{version}}", version)) }
                    }
                    @if signed {
                        @match &update.phase {
                            Phase::Checking => { small { (t("updateChecking")) } }
                            Phase::Downloading => { small { (t("updateDownloading")) } }
                            Phase::Installing => { small { (t("updateInstalling")) } }
                            Phase::Failed(reason) => {
                                p class="update-error" { (t(reason.message_key())) }
                            }
                            Phase::UpToDate => {
                                @if ready.is_none() {
                                    small { (t("updateUpToDate")) }
                                }
                            }
                            Phase::Idle | Phase::Restarting => {}
                        }
                    } @else if supported {
                        small { (t("updaterUnconfigured")) }
                    } @else {
                        small { (t("updaterUnsupported")) }
                    }
                }
                div class="controls" {
                    @if ready.is_some() {
                        button type="button" class="primary" data-action="restartToUpdate"
                            aria-disabled=[(!update.can_restart()).then_some("true")] {
                            (t("restartToUpdate"))
                        }
                    }
                    button type="button" data-action="checkUpdates"
                        data-release-metadata[supported && !signed] disabled[!supported && !signed]
                        aria-disabled=[update.phase.busy().then_some("true")] {
                        (icon("refresh")) (t("checkForUpdates"))
                    }
                }
            }
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn tool_row(language: &str, kind: Kind, prefs: &Value, tools: &Tools) -> Markup {
    let key = kind.preference();
    let current = prefs[key].as_str().unwrap_or_default();
    let (add, edit) = match kind {
        Kind::Editor => ("addCustomEditor", "editCustomEditor"),
        Kind::Terminal => ("addCustomTerminal", "editCustomTerminal"),
        Kind::AiTool => ("addCustomAiTool", "editCustomAiTool"),
    };
    let custom = &prefs[kind.custom_key()];
    let editable: Vec<_> = tools
        .list(kind)
        .iter()
        .filter(|tool| tray_core::tools::custom_tool(custom, &tool.command).is_some())
        .collect();
    html! {
        div class="row" {
            label for=(key) { (text(language, key)) }
            div class="controls" {
                select id=(key) data-select="defaultTool" data-kind=(kind.value()) {
                    option value="" selected[current.is_empty() || tools.option(kind, current).is_none()] {
                        (text(language, "systemDefault"))
                    }
                    @for tool in tools.list(kind) {
                        option value=(tool.command) selected[current == tool.command] { (tool.name) }
                    }
                }
                button type="button" class="icon-button" data-action="addTool" data-kind=(kind.value())
                    aria-label=(text(language, add)) title=(text(language, add)) {
                    (icon("add"))
                }
                div class="icon-button tool-edit-picker" {
                    span aria-hidden="true" {
                        (icon("pencil-outline"))
                    }
                    select data-select="editTool" data-kind=(kind.value())
                        aria-label=(text(language, edit)) title=(text(language, edit)) disabled[editable.is_empty()] {
                        option value="" { (text(language, edit)) }
                        @for tool in editable {
                            option value=(tool.command) { (tool.name) }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn tag_row(language: &str, tag: &str, tags: &[&str]) -> Markup {
    let t = |key| text(language, key);
    let (name, color) = tag_parts(tag);
    let style = format!("--tag-color:{}", color.unwrap_or(PRESET_COLORS[0]));
    let mut colors = PRESET_COLORS.to_vec();
    for color in tags.iter().filter_map(|tag| tag_parts(tag).1) {
        if !colors.contains(&color) {
            colors.push(color);
        }
    }
    html! {
        div class="tag-row" data-tag=(tag) {
            div class="row tag-summary" {
                span class="tag-chip" style=(style) { (icon("pricetag")) (name) }
                div class="controls" {
                    button type="button" data-action="editTag" { (icon("pencil-outline")) (t("editTag")) }
                    button type="button" data-action="removeTag" { (icon("trash-outline")) (t("deleteTag")) }
                }
            }
            form class="tag-editor" hidden {
                label class="tag-field" {
                    span { (t("tagName")) }
                    input name="name" value=(name) required;
                }
                div class="colors" role="group" aria-label=(t("tagColorOptions")) {
                    @for swatch in colors {
                        button type="button" class="swatch" data-action="chooseColor" data-color=(swatch)
                            aria-label=(swatch) style=(format!("background-color:{swatch}")) {
                            (icon("checkmark"))
                        }
                    }
                }
                label class="tag-field" {
                    span { (t("tagColor")) }
                    input name="color" value=(color.unwrap_or(PRESET_COLORS[0])) required;
                }
                div class="controls tag-actions" {
                    button type="button" data-action="cancelTag" { (t("cancel")) }
                    button class="primary" type="submit" { (t("save")) }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn desktop_uses_the_repository_release_version() {
        let config: Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let crate_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let repository_version = crate_dir
            .join("../../../package.json")
            .canonicalize()
            .unwrap();
        let version_source = crate_dir
            .join(config["version"].as_str().unwrap())
            .canonicalize()
            .expect("Tauri version must read the repository package.json");
        assert_eq!(version_source, repository_version);
    }

    #[test]
    fn renders_saved_locale_and_preferences_without_interpreting_project_html() {
        let config = json!({
            "user-preferences":{"locale":"pt","removeFromDiskByDefault":true},
            "projects":[{"id":"one","name":"<script>Favorite</script>","path":"/tmp/a","isFavorite":true,"tag":"test||#fff"}],
        });
        let fragment = render(
            config.as_object().unwrap(),
            0,
            cli::Status::default(),
            "2.2.9",
            false,
            &Snapshot::default(),
        )
        .unwrap();
        assert_eq!(fragment.language, "pt");
        assert_eq!(fragment.title, "Configurações");
        assert!(fragment.navigation.contains("Geral"));
        assert!(fragment.navigation.contains("Ferramentas"));
        assert_eq!(
            fragment.navigation.matches("role=\"tab\"").count(),
            Page::ALL.len()
        );
        assert_eq!(
            fragment.content.matches("role=\"tabpanel\"").count(),
            Page::ALL.len()
        );
        assert!(
            fragment
                .content
                .contains("data-page-panel=\"tools\" role=\"tabpanel\"")
        );
        assert!(
            fragment
                .navigation
                .contains("id=\"settings-tab-tools\" aria-controls=\"settings-page-tools\"")
        );
        assert_eq!(
            fragment
                .navigation
                .matches("aria-selected=\"true\"")
                .count(),
            1
        );
        assert!(fragment.content.contains("&lt;script&gt;Favorite"));
        assert!(
            fragment
                .content
                .contains("class=\"switch\" checked disabled")
        );
        assert!(fragment.content.contains("data-color=\"#fff\""));
        assert!(fragment.content.contains("<small>2.2.9</small>"));
        assert!(
            fragment
                .content
                .contains("data-action=\"saveFavorites\" disabled")
        );
        assert!(fragment.content.contains("data-favorites-empty hidden"));
        assert!(
            fragment
                .content
                .contains("data-action=\"discardFavorites\" disabled")
        );
        assert!(
            fragment
                .content
                .contains("aria-keyshortcuts=\"ArrowUp ArrowDown\"")
        );
        assert!(
            fragment
                .content
                .contains("aria-label=\"Reordenar &lt;script&gt;Favorite")
        );
    }

    #[test]
    fn requires_a_signed_release_channel_before_enabling_update_installation() {
        let config = json!({
            "app-updater-state":{"signedVersion":"9.0.0"},
            "user-preferences":{"checkUpdatesInBackground":true}
        });
        let config = config.as_object().unwrap();
        let installed = Snapshot {
            ready_version: Some("2.4.0".into()),
            ..Snapshot::default()
        };
        let preview = updates_section("en", config, "2.2.9", false, &installed).into_string();
        assert!(!preview.contains("data-action=\"restartToUpdate\""));
        let idle = updates_section("en", config, "2.2.9", true, &Snapshot::default()).into_string();
        assert!(!idle.contains("data-action=\"restartToUpdate\""));
        assert!(!idle.contains("9.0.0"));
        let release = updates_section("en", config, "2.2.9", true, &installed).into_string();
        assert!(release.contains("data-action=\"restartToUpdate\""));
        assert!(!release.contains("data-action=\"restartToUpdate\" disabled"));
        assert!(release.contains("Version 2.4.0 is ready."));
        assert!(
            release.contains("data-toggle=\"checkUpdatesInBackground\" class=\"switch\" checked")
        );
        let busy = Snapshot {
            phase: Phase::Downloading,
            ..installed
        };
        let downloading = updates_section("en", config, "2.2.9", true, &busy).into_string();
        assert!(downloading.contains("data-action=\"restartToUpdate\" aria-disabled=\"true\""));
    }

    #[test]
    fn renders_localized_update_failure_alongside_the_ready_version() {
        use super::super::updates::UpdateFailure;

        let update = Snapshot {
            phase: Phase::Failed(UpdateFailure::Verify),
            ready_version: Some("2.4.0".into()),
            ..Snapshot::default()
        };
        let config = Map::new();
        let release = updates_section("pt", &config, "2.2.9", true, &update).into_string();
        assert!(release.contains("A versão 2.4.0 está pronta."));
        assert!(release.contains("class=\"update-error\">Não foi possível validar a atualização."));
        assert!(release.contains("data-action=\"restartToUpdate\">Reiniciar para atualizar"));
    }

    #[test]
    fn signed_release_link_ignores_legacy_cached_urls() {
        let cached = "https://github.com/thejoaov/tray-link/releases/tag/v2.3.0";
        let config = json!({"app-updater-state":{"releasePageUrl":cached}});
        let config = config.as_object().unwrap();
        assert_eq!(Link::LatestRelease.url(config, false), cached);
        assert_eq!(Link::LatestRelease.url(config, true), LATEST_RELEASE);
    }

    #[test]
    fn editing_lists_custom_tools_with_no_global_default_selected() {
        let config = json!({
            "user-preferences": {
                "locale": "pt",
                "customEditors": [{"name": "Editor alternativo", "command": "fixture-editor"}],
                "customTerminals": [{"name": "Terminal alternativo", "command": "fixture-terminal"}],
                "customAiTools": [{"name": "Agente alternativo", "command": "fixture-ai"}],
            },
        });
        let fragment = render(
            config.as_object().unwrap(),
            0,
            cli::Status::default(),
            "3.0.1",
            false,
            &Snapshot::default(),
        )
        .unwrap();
        for (kind, command) in [
            ("editor", "fixture-editor"),
            ("terminal", "fixture-terminal"),
            ("aiTool", "fixture-ai"),
        ] {
            let selector = format!("data-select=\"editTool\" data-kind=\"{kind}\"");
            let (_, rest) = fragment.content.split_once(&selector).unwrap();
            let (options, _) = rest.split_once("</select>").unwrap();
            assert!(options.contains(&format!("value=\"{command}\"")));
            assert!(!options.contains("disabled"));
        }
    }
}
