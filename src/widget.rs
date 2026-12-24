use crate::{
    fetch_feed_with_force, now_secs, parse_pubdate, relative_text, resolve_default_topic,
    story_subtitle, topic_page, translate_or, Story,
};
use std::collections::{HashMap, HashSet};
use wox_plugin::{
    Context, GetWidgetSnapshotsOption, GetWidgetSnapshotsResult, OpenUrlOption, PluginResult,
    RunWidgetActionOption, RunWidgetActionResult, WidgetAction, WidgetEmptyState, WidgetItem,
    WidgetReason, WidgetRequest, WidgetSnapshot, WoxApi,
};

pub const STORIES_WIDGET_ID: &str = "stories";
const MAX_ITEMS: usize = 12;
// Match the default query count so widget and query share the same cache entry.
const WIDGET_FETCH_COUNT: i64 = 30;

fn normalize_open_target(raw: Option<&str>) -> &str {
    match raw.map(str::trim) {
        Some("comments") => "comments",
        _ => "article",
    }
}

fn story_target_url<'a>(story: &'a Story, open_target: &str) -> &'a str {
    if open_target == "comments" {
        if !story.comments.is_empty() {
            story.comments.as_str()
        } else {
            story.link.as_str()
        }
    } else if !story.link.is_empty() {
        story.link.as_str()
    } else {
        story.comments.as_str()
    }
}

fn resolve_widget_url(action_id: &str) -> Option<String> {
    if let Some(topic) = action_id.strip_prefix("open-topic/") {
        return Some(topic_page(&resolve_default_topic(topic)));
    }
    let url = action_id.strip_prefix("open/")?.trim();
    if url.starts_with("https://") || url.starts_with("http://") {
        return Some(url.to_string());
    }
    None
}

// Wox splits a 12-unit row into cards, then paginates list cards into up to
// three columns of three stories. A partial final page can have wider columns.
fn show_story_accessory(width: i32, total: usize, index: usize) -> bool {
    const ROWS_PER_COLUMN: usize = 3;
    const MIN_UNITS_WITH_ACCESSORY: i32 = 4;
    let page_size = (width / 3).clamp(1, 3) as usize * ROWS_PER_COLUMN;
    let page_start = index / page_size * page_size;
    let page_items = (total - page_start).min(page_size);
    let columns = page_items.div_ceil(ROWS_PER_COLUMN);
    width >= MIN_UNITS_WITH_ACCESSORY * columns as i32
}

fn build_stories_card(
    request: &WidgetRequest,
    topic: &str,
    topic_label: &str,
    open_target: &str,
    stories: &[Story],
    now: i64,
    by_label: &str,
    comments_label: &str,
    open_label: &str,
    rel_tr: &dyn Fn(&str) -> String,
) -> WidgetSnapshot {
    let mut items = Vec::new();
    let mut actions = Vec::new();
    let mut seen_actions = HashSet::new();

    let stories = &stories[..stories.len().min(MAX_ITEMS)];
    for (idx, story) in stories.iter().enumerate() {
        let title = if story.title.trim().is_empty() {
            "Untitled"
        } else {
            story.title.trim()
        };
        let subtitle = story_subtitle(
            &story.creator,
            story.comment_count,
            by_label,
            comments_label,
        );
        let accessory = if show_story_accessory(request.width, stories.len(), idx) {
            let mut parts = Vec::new();
            if story.points > 0 {
                parts.push(format!("{} ▲", story.points));
            }
            if let Some(ts) = parse_pubdate(&story.pub_date) {
                parts.push(relative_text(now - ts, rel_tr));
            }
            (!parts.is_empty()).then(|| parts.join(" · "))
        } else {
            None
        };

        let url = story_target_url(story, open_target);
        let action_id = if url.starts_with("https://") || url.starts_with("http://") {
            let aid = format!("open/{url}");
            if seen_actions.insert(aid.clone()) {
                actions.push(WidgetAction {
                    id: aid.clone(),
                    title: open_label.replace("{title}", title),
                    toolbar_title: Some(if open_target == "comments" {
                        "i18n:action.comments".into()
                    } else {
                        "i18n:action.open".into()
                    }),
                    search_aliases: Some(vec![format!("Open {title}")]),
                });
            }
            Some(aid)
        } else {
            None
        };

        items.push(WidgetItem {
            id: format!("{topic}-{idx}"),
            title: title.to_string(),
            subtitle: (!subtitle.is_empty()).then_some(subtitle),
            accessory,
            action_id,
            ..Default::default()
        });
    }

    let topic_action_id = format!("open-topic/{topic}");
    actions.push(WidgetAction {
        id: topic_action_id.clone(),
        title: "i18n:action.open_hn".into(),
        toolbar_title: Some("i18n:action.open_hn".into()),
        search_aliases: Some(vec!["Open Hacker News".into()]),
    });

    let title_override = if topic == "frontpage" {
        None
    } else {
        Some(format!("HN · {topic_label}"))
    };

    WidgetSnapshot {
        instance_id: request.instance_id.clone(),
        title: title_override,
        items: Some(items),
        actions: Some(actions),
        card_action_ids: Some(vec![topic_action_id]),
        empty_state: Some(WidgetEmptyState {
            title: "i18n:error.empty".into(),
            subtitle: Some("i18n:widget.empty_subtitle".into()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub(crate) fn snapshots(
    ctx: &Context,
    api: &WoxApi,
    option: GetWidgetSnapshotsOption,
) -> PluginResult<GetWidgetSnapshotsResult> {
    let manual = option.refresh_reason() == Some(WidgetReason::Manual);
    let requests: Vec<_> = option
        .instances
        .into_iter()
        .filter(|req| req.widget_id == STORIES_WIDGET_ID)
        .collect();
    if requests.is_empty() {
        return Ok(GetWidgetSnapshotsResult::default());
    }

    let by_label = translate_or(ctx, api, "label.by", "by");
    let comments_label = translate_or(ctx, api, "label.comments", "comments");
    let open_label = translate_or(ctx, api, "widget.open_story", "Open {title}");
    let rel_tr = |key: &str| {
        let en = match key {
            "rel.just_now" => "just now",
            "rel.minutes_ago" => "m ago",
            "rel.hours_ago" => "h ago",
            "rel.days_ago" => "d ago",
            "rel.minutes_later" => "m later",
            "rel.hours_later" => "h later",
            "rel.days_later" => "d later",
            _ => key,
        };
        translate_or(ctx, api, key, en)
    };

    let now = now_secs();
    let mut fetched_by_topic: HashMap<String, Result<Vec<Story>, String>> = HashMap::new();
    let mut snapshots = Vec::with_capacity(requests.len());

    for req in requests {
        let topic =
            resolve_default_topic(req.settings.get("topic").map(String::as_str).unwrap_or(""));
        let open_target =
            normalize_open_target(req.settings.get("open_target").map(String::as_str));
        let feed = fetched_by_topic
            .entry(topic.clone())
            .or_insert_with(|| fetch_feed_with_force(ctx, api, &topic, WIDGET_FETCH_COUNT, manual));

        match feed {
            Ok(stories) => {
                let topic_label = translate_or(ctx, api, &format!("topic.{topic}"), &topic);
                snapshots.push(build_stories_card(
                    &req,
                    &topic,
                    &topic_label,
                    open_target,
                    stories,
                    now,
                    &by_label,
                    &comments_label,
                    &open_label,
                    &rel_tr,
                ));
            }
            Err(err) => {
                snapshots.push(WidgetSnapshot {
                    instance_id: req.instance_id,
                    error: Some(err.clone()),
                    ..Default::default()
                });
            }
        }
    }

    Ok(GetWidgetSnapshotsResult { snapshots })
}

pub(crate) fn widget_action(
    ctx: &Context,
    api: &WoxApi,
    option: RunWidgetActionOption,
) -> PluginResult<RunWidgetActionResult> {
    if option.widget_id != STORIES_WIDGET_ID {
        return Ok(RunWidgetActionResult { success: false });
    }
    let Some(url) = resolve_widget_url(&option.action_id) else {
        return Ok(RunWidgetActionResult { success: false });
    };
    let res = api.open_url(ctx, OpenUrlOption::new(url));
    Ok(RunWidgetActionResult {
        success: res.success,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(key: &str) -> String {
        match key {
            "rel.hours_ago" => "h ago",
            _ => "just now",
        }
        .into()
    }

    #[test]
    fn builds_stories_card_for_article_and_comments_targets() {
        let stories: Vec<Story> = (1..=15)
            .map(|i| Story {
                title: format!("Story {i}"),
                link: format!("https://example.com/{i}"),
                comments: format!("https://news.ycombinator.com/item?id={i}"),
                creator: "alice".into(),
                pub_date: "2025-12-09T13:00:00Z".into(),
                points: 100 + i,
                comment_count: 10 + i,
            })
            .collect();
        let now = parse_pubdate("2025-12-09T15:00:00Z").unwrap();

        let article_card = build_stories_card(
            &WidgetRequest {
                instance_id: "w1".into(),
                width: 4,
                ..Default::default()
            },
            "frontpage",
            "Front page",
            "article",
            &stories,
            now,
            "by",
            "comments",
            "Open {title}",
            &tr,
        );
        assert_eq!(article_card.title, None);
        let items = article_card.items.unwrap();
        let actions = article_card.actions.unwrap();
        assert_eq!(items.len(), MAX_ITEMS);
        assert_eq!(
            items[0].action_id.as_deref(),
            Some("open/https://example.com/1")
        );
        assert_eq!(items[0].accessory.as_deref(), Some("101 ▲ · 2 h ago"));
        for item in &items {
            assert!(actions
                .iter()
                .any(|a| Some(&a.id) == item.action_id.as_ref()));
        }

        let comments_card = build_stories_card(
            &WidgetRequest {
                instance_id: "w2".into(),
                width: 3,
                ..Default::default()
            },
            "ask",
            "Ask HN",
            "comments",
            &stories,
            now,
            "by",
            "comments",
            "Open {title}",
            &tr,
        );
        assert_eq!(comments_card.title.as_deref(), Some("HN · Ask HN"));
        let compact_items = comments_card.items.unwrap();
        for (compact, wide) in compact_items.iter().zip(&items) {
            assert_eq!(compact.title, wide.title);
            assert_eq!(compact.subtitle, wide.subtitle);
            assert!(compact.accessory.is_none());
        }
        assert_eq!(
            compact_items[0].action_id.as_deref(),
            Some("open/https://news.ycombinator.com/item?id=1")
        );
    }

    #[test]
    fn accessories_follow_available_space_per_column() {
        for width in 3..=12 {
            for index in 0..MAX_ITEMS {
                let expected = matches!(width, 4 | 5 | 8 | 12) || (width >= 9 && index >= 9);
                assert_eq!(
                    show_story_accessory(width, MAX_ITEMS, index),
                    expected,
                    "width {width}, story {index}"
                );
            }
        }
        assert!(show_story_accessory(6, 3, 0));
        assert!(!show_story_accessory(6, 4, 0));
        assert!(!show_story_accessory(0, 1, 0));
    }

    #[test]
    fn validates_widget_action_urls() {
        assert_eq!(
            resolve_widget_url("open/https://example.com/a").as_deref(),
            Some("https://example.com/a")
        );
        assert_eq!(resolve_widget_url("open/javascript:alert(1)"), None);
        assert_eq!(
            resolve_widget_url("open-topic/ask").as_deref(),
            Some("https://news.ycombinator.com/ask")
        );
    }
}
