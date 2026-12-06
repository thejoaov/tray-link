use std::collections::HashMap;
use std::sync::LazyLock;

use maud::{Markup, html};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tray_core::project_list::{GroupingMode, ListInput, Row, SortMode, project_list_view};

use super::data;
use super::tools::{Kind, Tool, Tools};
use crate::local_views::{self, PREFERENCES, locale};

static TRANSLATIONS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../translations/desktop-popover.json"))
        .expect("desktop popover translations must be valid JSON")
});

const RECENTS: &str = "header-recents";
pub(crate) const PRESET_COLORS: [&str; 7] = [
    "#007AFF", "#34C759", "#FF9500", "#FF3B30", "#AF52DE", "#FFCC00", "#5856D6",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Navigation {
    pub sort: SortMode,
    pub search: String,
    pub locale: String,
    pub menu: Option<String>,
    pub defaults: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fragment {
    toolbar: String,
    list: String,
    footer: String,
    locale: &'static str,
    placeholder: &'static str,
    clear_label: &'static str,
    git_labels: [&'static str; 5],
}

pub fn text(language: &str, key: &str) -> &'static str {
    TRANSLATIONS[language][key]
        .as_str()
        .or_else(|| TRANSLATIONS["en"][key].as_str())
        .unwrap_or_else(|| local_views::text(language, key))
}

pub fn document() -> Markup {
    local_views::document(
        "en",
        "Tray Link",
        "./popover.css",
        "./popover.js",
        html! {
            main id="popover" data-platform=(std::env::consts::OS) {
                header id="toolbar" {}
                div class="search-box" {
                    (icon("search-outline"))
                    input id="project-search" type="search" autocomplete="off" spellcheck="false";
                    button id="clear-search" type="button" hidden { (icon("close-circle")) }
                }
                div id="project-list" {}
                p id="popover-error" role="alert" hidden {}
                footer id="footer" {}
            }
        },
    )
}

pub fn render(config: &Map<String, Value>, state: Navigation) -> Result<Fragment, String> {
    let prefs = config.get(PREFERENCES).unwrap_or(&Value::Null);
    let language = locale(Some(prefs));
    let grouping: GroupingMode =
        serde_json::from_value(prefs["groupingMode"].clone()).unwrap_or_default();
    let mut projects = config
        .get("projects")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    data::sort_projects(&mut projects);
    let mut collapsed: HashMap<String, bool> = config
        .get("collapsed-sections")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| value.as_bool().map(|value| (key.to_owned(), value)))
        .collect();
    if config
        .get("favorites-collapsed")
        .is_some_and(|value| value.as_bool() == Some(true) || value.as_str() == Some("true"))
    {
        collapsed.entry("header-favorites".into()).or_insert(true);
    }

    // Discard only individually malformed records so one old entry cannot empty the view.
    let entries: Vec<_> = projects
        .into_iter()
        .filter_map(|value| {
            let typed = serde_json::from_value(value.clone()).ok()?;
            Some((typed, value))
        })
        .collect();
    let (typed, projects): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
    let has_query = !state.search.trim().is_empty();
    let tools = Tools::read(config, prefs, prefs["showAppIcons"].as_bool() == Some(true));
    let edit_mode = state.sort == SortMode::Manual && grouping == GroupingMode::None && !has_query;
    let input = ListInput {
        projects: typed,
        sort_mode: state.sort,
        grouping_mode: grouping,
        search: state.search,
        collapsed,
        locale: state.locale,
    };
    let view = project_list_view(&input)?;
    let list = html! {
        @if prefs["showRecentProjects"].as_bool() != Some(false) && !view.recent.is_empty() {
            section class="recents" {
                (heading(RECENTS, text(language, "recent"), closed(&input, RECENTS)))
                @if !closed(&input, RECENTS) {
                    div class="recent-items" {
        @for &index in &view.recent { (recent(&projects[index], prefs, &tools, language)) }
                    }
                }
            }
        }
        @if view.rows.is_empty() {
            div class="empty-state" {
                p { (text(language, if has_query { "noProjectsFound" } else { "noProjectsYet" })) }
                p { (text(language, if has_query { "adjustSearchOrAddProject" } else { "clickToAddProject" })) }
            }
        }
        @for row in &view.rows {
            @match row {
                Row::Header { id, label, label_key } => {
                    (heading(id, label_key.map(|key| text(language, key)).unwrap_or(label), closed(&input, id)))
                }
                Row::Project { id, project_index, display_index, .. } => {
                    @let project = &projects[*project_index];
                    article class="project" data-row=(id) data-project-id=(project["id"].as_str().unwrap_or_default()) {
                        (project_row(project, prefs, &tools, *display_index, edit_mode, language))
                        @if !edit_mode && state.menu.as_deref() == Some(id.as_str()) {
                            (project_menu(project, prefs, &tools, language, state.defaults, &view.tags))
                        }
                    }
                }
            }
        }
    };
    let footer = html! {
        div class="footer-divider" {}
        button type="button" data-action="settings" { (text(language, "settingsMenu")) }
        button type="button" data-action="quit" { (text(language, "quit")) span class="shortcut" { "⌘ Q" } }
    };
    Ok(Fragment {
        toolbar: toolbar(language, grouping, state.sort).into_string(),
        list: list.into_string(),
        footer: footer.into_string(),
        locale: language,
        placeholder: text(language, "searchProjects"),
        clear_label: text(language, "clearSearch"),
        git_labels: [
            "gitBranch",
            "gitDetached",
            "gitChanged",
            "gitAhead",
            "gitBehind",
        ]
        .map(|key| text(language, key)),
    })
}

fn closed(input: &ListInput, id: &str) -> bool {
    input.collapsed.get(id) == Some(&true)
}

fn toolbar(language: &str, grouping: GroupingMode, sort: SortMode) -> Markup {
    let (group_key, group_icon) = match grouping {
        GroupingMode::Tag => ("groupTag", "pricetag-outline"),
        GroupingMode::ParentFolder => ("groupParentFolder", "folder-outline"),
        GroupingMode::Alphabetical => ("groupAlphabetical", "list-outline"),
        GroupingMode::None => ("groupNone", "list-outline"),
    };
    let (sort_key, sort_icon, arrow) = match sort {
        SortMode::Manual => ("sortProjectsDefault", "swap-vertical-outline", None),
        SortMode::AlphaAsc => (
            "sortProjectsAlphabeticalAsc",
            "text-outline",
            Some("arrow-up"),
        ),
        SortMode::AlphaDesc => (
            "sortProjectsAlphabeticalDesc",
            "text-outline",
            Some("arrow-down"),
        ),
        SortMode::DateAsc => ("sortProjectsDateAsc", "calendar-outline", Some("arrow-up")),
        SortMode::DateDesc => (
            "sortProjectsDateDesc",
            "calendar-outline",
            Some("arrow-down"),
        ),
    };
    html! {
        h1 { (text(language, "projects")) }
        div class="header-actions" {
            button class="control" type="button" data-action="group" aria-label=(text(language, group_key)) { (icon(group_icon)) }
            button class="control" type="button" data-action="sort" aria-label=(text(language, sort_key)) {
                (icon(sort_icon)) @if let Some(arrow) = arrow { span class="sort-direction" { (icon(arrow)) } }
            }
            button class="control" type="button" data-action="add" aria-label=(text(language, "addProject")) { (icon("add")) }
            button class="control remote-add" type="button" data-action="addRemote" aria-label=(text(language, "addRemoteProject")) title=(text(language, "addRemoteProject")) {
                (icon("terminal-outline")) span class="remote-add-plus" aria-hidden="true" { "+" }
            }
        }
    }
}

fn heading(id: &str, title: &str, is_closed: bool) -> Markup {
    let (label, color) = tag_parts(title);
    html! {
        button type="button" class="section-heading" data-action="collapse" data-section=(id) aria-expanded=(if is_closed { "false" } else { "true" }) {
            @if let Some(color) = color { span class="tag-dot" style=(format!("background-color:{color}")) {} }
            (if label.is_empty() { title } else { label })
            span class="section-chevron" { (icon(if is_closed { "chevron-forward-outline" } else { "chevron-down-outline" })) }
        }
    }
}

fn recent(project: &Value, prefs: &Value, tools: &Tools, language: &str) -> Markup {
    let kind = Kind::from_saved(
        project["lastOpenedTool"]["type"]
            .as_str()
            .unwrap_or_default(),
    );
    let mut option = project["lastOpenedTool"]["command"]
        .as_str()
        .and_then(|command| tools.option(kind, command))
        .or_else(|| {
            tools
                .selected(prefs, project, kind)
                .and_then(|command| tools.option(kind, command))
        });
    if !project["remote"].is_null() {
        option = None;
    }
    let disabled = wsl_unavailable(project);
    let (_, color) = tag_parts(project["tag"].as_str().unwrap_or_default());
    html! {
        button class="recent-item" type="button" data-action="recent" data-id=(project["id"].as_str().unwrap_or_default())
            disabled[disabled] title=[disabled.then(|| text(language, "wslRequiresWindows"))] {
            span class="recent-circle" style=(accent(color)) { (tool_icon(option, kind)) }
            span class="recent-name" { (project["name"].as_str().unwrap_or_default()) }
        }
    }
}

fn project_row(
    project: &Value,
    prefs: &Value,
    tools: &Tools,
    index: usize,
    edit_mode: bool,
    language: &str,
) -> Markup {
    let name = project["name"].as_str().unwrap_or_default();
    let path = project["path"].as_str().unwrap_or_default();
    let id = project["id"].as_str().unwrap_or_default();
    let (tag, color) = tag_parts(project["tag"].as_str().unwrap_or_default());
    let favorite = project["isFavorite"].as_bool() == Some(true);
    let remote = !project["remote"].is_null();
    let disabled = wsl_unavailable(project);
    html! {
        div class="project-info" {
            div class="project-name-row" {
                h2 { @if prefs["showProjectPositions"].as_bool() != Some(false) { (index + 1) ". " } (name) }
                @if project["migrated"].as_bool() == Some(true) { span class="project-chip" { "migrated" } }
                @if project["source"].as_str() == Some("cli") { span class="project-chip" { "cli" } }
                @if remote { span class="project-chip" { (if project["remote"]["transport"] == "wsl" { "WSL" } else { "SSH" }) } }
                @if !tag.is_empty() { span class="tag-chip" style=(accent(color)) { (icon("pricetag")) (tag) } }
            }
            div class="project-path" title=(path) { (path) }
            @if !remote { div class="project-git" data-git-id=(id) hidden {} }
        }
        div class="project-actions" {
            @if remote {
                @for (kind, key) in [(Kind::Editor, "openRemoteEditor"), (Kind::Terminal, "openRemoteTerminal")] {
                    @let label = text(language, if disabled { "wslRequiresWindows" } else { key });
                    button class="control" type="button" data-action="launch" data-id=(id) data-kind=(kind.value()) aria-label=(label) title=(label)
                        disabled[disabled] {
                        (tool_icon(None, kind))
                    }
                }
            } @else {
                @for (kind, label) in [(Kind::Editor, "Open in editor"), (Kind::Terminal, "Open in terminal"), (Kind::AiTool, "Open in AI tool")] {
                    @if !matches!(kind, Kind::AiTool) || !tools.list(kind).is_empty() {
                        button class="control" type="button" data-action="launch" data-id=(id) data-kind=(kind.value()) aria-label=(label) {
                            (tool_icon(tools.selected(prefs, project, kind).and_then(|command| tools.option(kind, command)), kind))
                        }
                    }
                }
                (action_icon("folder", id, "Open in finder", "folder-open-outline"))
            }
            button class=(if favorite { "control favorite" } else { "control" }) type="button" data-action="favorite" data-id=(id) data-favorite=(if favorite { "false" } else { "true" }) aria-label=(text("en", if favorite { "unmarkAsFavorite" } else { "markAsFavorite" })) {
                (icon(if favorite { "star" } else { "star-outline" }))
            }
            @if edit_mode {
                button class="control drag-handle" type="button" aria-label=(text(language, "reorder")) data-drag=(id) { (icon("reorder-three-outline")) }
            }
            (action_icon("remove", id, "Remove project", "trash-outline"))
            @if !edit_mode { (action_icon("menu", id, text(language, "moreActions"), "ellipsis-horizontal")) }
        }
    }
}

fn wsl_unavailable(project: &Value) -> bool {
    !cfg!(windows) && project["remote"]["transport"] == "wsl"
}

fn project_menu(
    project: &Value,
    prefs: &Value,
    tools: &Tools,
    language: &str,
    defaults: bool,
    tags: &[String],
) -> Markup {
    let id = project["id"].as_str().unwrap_or_default();
    let remote = !project["remote"].is_null();
    let (tag, chosen) = tag_parts(project["tag"].as_str().unwrap_or_default());
    let mut colors = PRESET_COLORS.to_vec();
    for value in tags {
        if let (_, Some(color)) = tag_parts(value)
            && !colors.contains(&color)
        {
            colors.push(color);
        }
    }
    html! {
        div class="context-menu" {
            header class="context-heading" {
                (text(language, "moreActions"))
                div {
                    @if !remote {
                        button class="control" type="button" data-action="defaults" { (text(language, if defaults { "done" } else { "selectProjectDefaults" })) }
                    }
                    (action_icon("menu", id, text(language, "close"), "close"))
                }
            }
            @for kind in Kind::ALL {
                @if !remote && !tools.list(kind).is_empty() {
                    h3 { (text(language, kind.title())) }
                    div class="context-actions" {
                        @for option in tools.list(kind) {
                            button class=(if project[kind.preference()].as_str() == Some(option.command.as_str()) { "control tool selected" } else { "control tool" })
                                type="button" data-action=(if defaults { "defaultTool" } else { "launch" }) data-id=(id) data-kind=(kind.value()) data-command=(option.command) {
                                (tool_icon(Some(option), kind)) (option.name)
                                @if tools.global(prefs, kind) == Some(option.command.as_str()) { " *" }
                            }
                        }
                    }
                }
            }
            h3 { (text(language, "tagLabel")) }
            div class="context-actions" {
                @if !tag.is_empty() {
                    span class="tag-chip" style=(accent(chosen)) {
                        (icon("pricetag")) (tag)
                        button type="button" class="tag-remove" data-action="tag" data-id=(id) data-tag="" aria-label=(text(language, "deleteTag")) { (icon("close-circle")) }
                    }
                }
                @for value in tags {
                    @if Some(value.as_str()) != project["tag"].as_str() {
                        @let (name, color) = tag_parts(value);
                        button type="button" class="tag-chip tag-option" style=(accent(color)) data-action="tag" data-id=(id) data-tag=(value) { (icon("pricetag-outline")) (name) }
                    }
                }
                button type="button" class="tag-chip tag-option" data-local="edit-tag" { (icon("add")) (text(language, "tagLabel")) }
            }
            form class="tag-form" data-project=(id) hidden {
                div class="tag-form-row" {
                    input name="name" value=(tag) placeholder=(text(language, "editTagPlaceholder")) aria-label=(text(language, "tagName"));
                    button type="submit" class="control" { (text(language, "save")) }
                    button type="button" class="control" data-local="cancel-tag" aria-label=(text(language, "cancel")) { (icon("close")) }
                }
                div class="color-row" {
                    @for color in colors {
                        button type="button" class="color-swatch" style=(format!("background-color:{color}")) data-local="color" data-color=(color) aria-label=(color) aria-pressed=(if Some(color) == chosen { "true" } else { "false" }) { (icon("checkmark")) }
                    }
                    input name="color" value=(chosen.unwrap_or(PRESET_COLORS[0])) placeholder="#HEX or rgb(a)" aria-label=(text(language, "tagColor"));
                }
            }
        }
    }
}

pub(crate) fn tag_parts(value: &str) -> (&str, Option<&str>) {
    let mut parts = value.trim().split("||");
    (
        parts.next().unwrap_or_default(),
        parts.next().filter(|color| valid_color(color)),
    )
}

pub fn valid_color(color: &str) -> bool {
    if let Some(hex) = color.strip_prefix('#') {
        return [3, 4, 6, 8].contains(&hex.len())
            && hex.bytes().all(|byte| byte.is_ascii_hexdigit());
    }
    let channels = color
        .strip_prefix("rgba(")
        .or_else(|| color.strip_prefix("rgb("));
    channels
        .and_then(|channels| channels.strip_suffix(')'))
        .is_some_and(|channels| {
            !channels.is_empty()
                && channels
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || b" ,.%-+".contains(&byte))
        })
}

fn accent(color: Option<&str>) -> String {
    format!("--tag-color:{}", color.unwrap_or(PRESET_COLORS[0]))
}

fn action_icon(action: &str, id: &str, label: &str, symbol: &str) -> Markup {
    html! { button class="control" type="button" data-action=(action) data-id=(id) aria-label=(label) { (icon(symbol)) } }
}

fn tool_icon(tool: Option<&Tool>, kind: Kind) -> Markup {
    match tool.and_then(|tool| tool.artwork.as_deref()) {
        Some(artwork) => html! { img class="tool-icon" src=(artwork) alt=""; },
        None => icon(kind.icon()),
    }
}

pub(crate) fn icon(name: &str) -> Markup {
    // From the same Ionicons glyph map as the shipped renderer.
    let glyph = match name {
        "list-outline" => '\u{f3bf}',
        "swap-vertical-outline" => '\u{f5b4}',
        "text-outline" => '\u{f5cc}',
        "calendar-outline" => '\u{f1d6}',
        "arrow-up" => '\u{f145}',
        "arrow-down" => '\u{f12d}',
        "add" => '\u{f103}',
        "search-outline" => '\u{f563}',
        "close-circle" => '\u{f24b}',
        "code-slash-outline" => '\u{f26f}',
        "terminal-outline" => '\u{f5c9}',
        "sparkles-outline" => '\u{f58d}',
        "folder-open-outline" => '\u{f327}',
        "folder-outline" => '\u{f329}',
        "star" => '\u{f595}',
        "star-outline" => '\u{f599}',
        "reorder-three-outline" => '\u{f52a}',
        "document-text-outline" => '\u{f2b4}',
        "download-outline" => '\u{f2ba}',
        "refresh" => '\u{f514}',
        "open-outline" => '\u{f488}',
        "rocket-outline" => '\u{f548}',
        "save-outline" => '\u{f551}',
        "pencil-outline" => '\u{f49d}',
        "trash-outline" => '\u{f5f6}',
        "ellipsis-horizontal" => '\u{f2ce}',
        "close" => '\u{f24a}',
        "pricetag" => '\u{f4ea}',
        "pricetag-outline" => '\u{f4eb}',
        "checkmark" => '\u{f21d}',
        "chevron-forward-outline" => '\u{f23f}',
        "chevron-down-outline" => '\u{f236}',
        _ => return html! {},
    };
    html! { span class="glyph" aria-hidden="true" { (glyph) } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renders_localized_rows_and_escapes_project_content() {
        let config = json!({
            "user-preferences": {"locale":"pt", "groupingMode":"tag"},
            "projects": [{"id":"some", "name":"<script>Projeto</script>","path":"/test/a&b","tag":"Design||#34C759"}]
        });
        let rendered = render(
            config.as_object().unwrap(),
            Navigation {
                sort: SortMode::Manual,
                search: String::new(),
                locale: "pt".into(),
                menu: None,
                defaults: false,
            },
        )
        .unwrap();
        assert!(rendered.toolbar.contains("Projetos"));
        assert!(
            rendered
                .list
                .contains("&lt;script&gt;Projeto&lt;/script&gt;")
        );
        assert!(rendered.list.contains("/test/a&amp;b"));
        assert!(rendered.list.contains("--tag-color:#34C759"));
        assert!(rendered.footer.contains("Configurações"));
    }
}
