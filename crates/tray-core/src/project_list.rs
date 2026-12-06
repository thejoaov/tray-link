use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate};
use icu_casemap::CaseMapper;
use icu_collator::options::{CollatorOptions, Strength};
use icu_collator::preferences::CollationNumericOrdering;
use icu_collator::{Collator, CollatorPreferences};
use icu_locale_core::Locale;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SortMode {
    Manual,
    AlphaAsc,
    AlphaDesc,
    DateAsc,
    DateDesc,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum GroupingMode {
    Tag,
    ParentFolder,
    Alphabetical,
    #[default]
    #[serde(other)]
    None,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub position: Option<f64>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub last_opened_at: Option<String>,
    #[serde(default)]
    pub is_favorite: bool,
    #[serde(default)]
    pub favorite_position: Option<f64>,
    #[serde(default)]
    pub tag: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListInput {
    pub projects: Vec<Project>,
    pub sort_mode: SortMode,
    pub grouping_mode: GroupingMode,
    pub search: String,
    pub collapsed: HashMap<String, bool>,
    pub locale: String,
}

#[derive(Serialize)]
pub struct ListView {
    pub rows: Vec<Row>,
    pub tags: Vec<String>,
    pub recent: Vec<usize>,
}

#[derive(Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Row {
    Header {
        id: String,
        label: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        label_key: Option<&'static str>,
    },
    Project {
        id: String,
        project_index: usize,
        is_favorite_section: bool,
        display_index: usize,
    },
}

fn parse_locale(language: &str) -> Locale {
    language
        .parse()
        .unwrap_or(icu_locale_core::locale!("en-US"))
}

fn primary_numeric_collator(
    locale: &Locale,
) -> Result<icu_collator::CollatorBorrowed<'static>, String> {
    let mut preferences = CollatorPreferences::from(locale);
    preferences.numeric_ordering = Some(CollationNumericOrdering::True);
    let mut options = CollatorOptions::default();
    options.strength = Some(Strength::Primary);
    Collator::try_new(preferences, options).map_err(|error| error.to_string())
}

pub fn sort_tag_names(tags: &mut [&str], language: &str) -> Result<(), String> {
    fn tag_name(raw: &str) -> &str {
        raw.split_once("||").map_or(raw, |(name, _)| name)
    }

    let collator = primary_numeric_collator(&parse_locale(language))?;
    tags.sort_by(|a, b| collator.compare(tag_name(a), tag_name(b)));
    Ok(())
}

pub fn project_list_view(input: &ListInput) -> Result<ListView, String> {
    let locale = parse_locale(&input.locale);
    let collator = primary_numeric_collator(&locale)?;
    let projects = &input.projects;
    let mut sorted: Vec<usize> = (0..projects.len()).collect();
    match input.sort_mode {
        SortMode::Manual => sorted.sort_by(|&left, &right| {
            position(projects[left].position).total_cmp(&position(projects[right].position))
        }),
        SortMode::AlphaAsc | SortMode::AlphaDesc => sorted.sort_by(|&left, &right| {
            let (left, right) = match input.sort_mode {
                SortMode::AlphaDesc => (&projects[right], &projects[left]),
                _ => (&projects[left], &projects[right]),
            };
            collator
                .compare(&left.name, &right.name)
                .then_with(|| collator.compare(&left.path, &right.path))
        }),
        SortMode::DateAsc => {
            sorted.sort_by_cached_key(|&index| timestamp(&projects[index].created_at))
        }
        SortMode::DateDesc => {
            sorted.sort_by_cached_key(|&index| Reverse(timestamp(&projects[index].created_at)))
        }
    }

    let mut seen = HashSet::new();
    let mut tags: Vec<String> = sorted
        .iter()
        .filter_map(|&index| projects[index].tag.as_deref().map(trim))
        .filter(|tag| !tag.is_empty() && seen.insert(*tag))
        .map(str::to_owned)
        .collect();
    tags.sort_by(|a, b| collator.compare(a, b));

    let mapper = CaseMapper::new();
    let query = mapper.lowercase_to_string(trim(&input.search), &locale.id);
    let mut rows = Vec::new();
    if !query.is_empty() {
        let matched = sorted.into_iter().filter(|&index| {
            let project = &projects[index];
            let candidate = format!("{} {}", project.name, project.path);
            mapper
                .lowercase_to_string(&candidate, &locale.id)
                .contains(query.as_ref())
        });
        append_projects(&mut rows, projects, matched, 0, false);
        return Ok(ListView {
            rows,
            tags,
            recent: Vec::new(),
        });
    }

    let mut recent: Vec<usize> = (0..projects.len())
        .filter(|&index| {
            projects[index]
                .last_opened_at
                .as_ref()
                .is_some_and(|date| !date.is_empty())
        })
        .collect();
    recent.sort_by_cached_key(|&index| {
        Reverse(timestamp(
            projects[index].last_opened_at.as_deref().unwrap_or(""),
        ))
    });
    recent.truncate(5);

    let is_collapsed = |id: &str| input.collapsed.get(id) == Some(&true);
    if input.sort_mode == SortMode::Manual && input.grouping_mode == GroupingMode::None {
        append_projects(&mut rows, projects, sorted, 0, false);
        return Ok(ListView { rows, tags, recent });
    }

    let mut favorites: Vec<usize> = sorted
        .iter()
        .copied()
        .filter(|&index| projects[index].is_favorite)
        .collect();
    let has_favorites = !favorites.is_empty();
    if has_favorites {
        if input.sort_mode == SortMode::Manual {
            favorites.sort_by(|&left, &right| {
                position(projects[left].favorite_position)
                    .total_cmp(&position(projects[right].favorite_position))
            });
        }
        rows.push(header("header-favorites", "", Some("favorites")));
        if !is_collapsed("header-favorites") {
            append_projects(&mut rows, projects, favorites, 0, true);
        }
    }

    let (prefix, last) = match input.grouping_mode {
        GroupingMode::Tag => ("tag", Some("")),
        GroupingMode::ParentFolder => ("folder", None),
        GroupingMode::Alphabetical => ("letter", Some("#")),
        GroupingMode::None => {
            if has_favorites {
                rows.push(header("header-all-projects", "", Some("projectsTitle")));
            }
            if !has_favorites || !is_collapsed("header-all-projects") {
                append_projects(&mut rows, projects, 0..projects.len(), 0, false);
            }
            return Ok(ListView { rows, tags, recent });
        }
    };

    // Keep the reference's property enumeration order when collation weights are equal.
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    let mut group_indices = HashMap::new();
    for index in sorted
        .into_iter()
        .filter(|&index| !projects[index].is_favorite)
    {
        let project = &projects[index];
        let label = match input.grouping_mode {
            GroupingMode::Tag => trim(project.tag.as_deref().unwrap_or("")).to_owned(),
            GroupingMode::ParentFolder => parent_group(&project.path).to_owned(),
            GroupingMode::Alphabetical => alphabetical_group(&project.name),
            GroupingMode::None => unreachable!(),
        };
        let group = *group_indices.entry(label.clone()).or_insert_with(|| {
            groups.push((label, Vec::new()));
            groups.len() - 1
        });
        groups[group].1.push(index);
    }
    groups.sort_by(|(a, _), (b, _)| {
        let left_last = Some(a.as_str()) == last;
        let right_last = Some(b.as_str()) == last;
        left_last
            .cmp(&right_last)
            .then_with(|| collator.compare(a, b))
            .then_with(|| javascript_index(a).cmp(&javascript_index(b)))
    });
    let mut first = 0;
    for (label, indices) in groups {
        let mut label_key = None;
        let id = if label.is_empty() {
            label_key = Some("uncategorized");
            format!("header-{prefix}-uncategorized")
        } else {
            format!("header-{prefix}-{label}")
        };
        let collapsed = is_collapsed(&id);
        rows.push(Row::Header {
            id,
            label,
            label_key,
        });
        if !collapsed {
            let count = indices.len();
            append_projects(&mut rows, projects, indices, first, false);
            first += count;
        }
    }
    Ok(ListView { rows, tags, recent })
}

fn append_projects(
    rows: &mut Vec<Row>,
    projects: &[Project],
    indices: impl IntoIterator<Item = usize>,
    start: usize,
    is_favorite_section: bool,
) {
    rows.extend(
        indices
            .into_iter()
            .enumerate()
            .map(|(offset, project_index)| {
                let id = &projects[project_index].id;
                Row::Project {
                    id: if is_favorite_section {
                        format!("fav-{id}")
                    } else {
                        id.clone()
                    },
                    project_index,
                    is_favorite_section,
                    display_index: start + offset,
                }
            }),
    );
}

fn header(id: &str, label: &str, label_key: Option<&'static str>) -> Row {
    Row::Header {
        id: id.into(),
        label: label.into(),
        label_key,
    }
}

fn trim(value: &str) -> &str {
    value.trim_matches(|character: char| {
        character == '\u{feff}' || (character != '\u{85}' && character.is_whitespace())
    })
}

fn alphabetical_group(name: &str) -> String {
    let initial = trim(name)
        .chars()
        .next()
        .map(|character| character.to_uppercase().collect::<String>())
        .unwrap_or_default();
    if ("A"..="Z").contains(&initial.as_str()) {
        initial
    } else {
        "#".into()
    }
}

fn parent_group(path: &str) -> &str {
    if let Some((scheme, remainder)) = path.split_once("://")
        && matches!(scheme, "ssh" | "wsl")
        && let Some((target, _)) = remainder.split_once('/')
    {
        return &path[..scheme.len() + 3 + target.len()];
    }
    path.rsplit('/')
        .map(trim)
        .filter(|part| !part.is_empty())
        .nth(1)
        .unwrap_or("/")
}

fn javascript_index(label: &str) -> u32 {
    label
        .parse::<u32>()
        .ok()
        .filter(|index| index.to_string() == label)
        .unwrap_or(u32::MAX)
}

fn position(value: Option<f64>) -> f64 {
    value
        .filter(|value| value.is_finite() && *value != 0.0)
        .unwrap_or(0.0)
}

fn timestamp(value: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(value)
        .map(|date| date.timestamp_millis())
        .ok()
        .or_else(|| {
            NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)
                .map(|date| date.and_utc().timestamp_millis())
        })
}
