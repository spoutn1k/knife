//! Links for sharing recipes in chats, at `/r/{id}`.
//!
//! Chat apps fetch a shared link without running spoon, so they would only
//! see its `index.html`. A share link is instead a small page with the
//! recipe's name, author and labels as Open Graph tags, for the chat's
//! preview, and a script sending browsers on to the recipe's page in spoon.
//!
//! The page is served without a token, so anyone with a share link can see
//! the recipe's name, author and labels, but nothing else of the recipe
//! book.

use crate::routes::Path;
use crate::store::{Store, StoreError};
use axum::Router;
use axum::extract::State;
use axum::http::header;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use knife_core::{Label, Recipe, simplify};
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) fn router(store: Arc<Store>) -> Router {
    Router::new()
        .route("/r/{id}", get(share_page))
        .with_state(store)
}

/// The share page, previewing the recipe when it exists. spoon shows its own
/// page for a missing recipe.
async fn share_page(State(store): State<Arc<Store>>, Path(id): Path<String>) -> Response {
    let found = async {
        let recipe = store.get_recipe(&id.as_str().into()).await?.recipe;
        Ok::<_, StoreError>((recipe, store.list_labels("").await?))
    };
    let (recipe, labels) = match found.await {
        Ok((recipe, labels)) => (Some(recipe), labels),
        Err(StoreError::NotFound(_)) => (None, vec![]),
        // Browsers still reach the recipe without a preview.
        Err(e) => {
            tracing::error!("previewing recipe {id}: {e}");
            (None, vec![])
        }
    };
    // Through Hosting's CDN, so renamed recipes are not previewed with their
    // old name.
    (
        [(header::CACHE_CONTROL, "no-cache")],
        Html(page(&id, recipe.as_ref(), &labels)),
    )
        .into_response()
}

/// The share page for the recipe `id`, which is `recipe` when it exists.
/// `labels` gives its tags their display names.
///
/// Browsers are sent on by a script rather than a redirect or a meta
/// refresh, which link preview crawlers would follow to spoon's page.
fn page(id: &str, recipe: Option<&Recipe>, labels: &[Label]) -> String {
    let target = format!("/recipes/{}", encode_segment(id));
    let mut head = String::new();
    let title = match recipe {
        Some(recipe) => {
            let name = escape(&recipe.name);
            head.push_str(&format!(
                r#"<meta property="og:type" content="article"><meta property="og:site_name" content="knife"><meta property="og:title" content="{name}">"#
            ));
            let tags = tag_names(recipe, labels);
            for tag in &tags {
                let tag = escape(tag);
                head.push_str(&format!(r#"<meta property="article:tag" content="{tag}">"#));
            }
            if let Some(description) = description(&recipe.author, &tags) {
                let description = escape(&description);
                head.push_str(&format!(
                    r#"<meta property="og:description" content="{description}"><meta name="description" content="{description}">"#
                ));
            }
            name
        }
        None => "knife".into(),
    };
    format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>{title}</title>{head}<script>location.replace("{target}")</script></head><body><a href="{target}">{title}</a></body></html>"#
    )
}

/// The display names of `recipe`'s tags, most used first, then by name, as
/// on its page in spoon. A tag without a label keeps its simple name.
fn tag_names<'a>(recipe: &'a Recipe, labels: &'a [Label]) -> Vec<&'a str> {
    let labels: HashMap<&str, &Label> =
        labels.iter().map(|l| (l.simple_name.as_str(), l)).collect();
    let mut tags: Vec<_> = recipe
        .tags
        .iter()
        .map(|tag| match labels.get(tag.as_str()) {
            Some(label) => (label.name.as_str(), label.recipe_count),
            None => (tag.as_str(), 0),
        })
        .collect();
    tags.sort_by_key(|&(name, count)| (std::cmp::Reverse(count), simplify(name)));
    tags.into_iter().map(|(name, _)| name).collect()
}

/// "From Grandma · Dessert, Français", or the part there is.
fn description(author: &str, tags: &[&str]) -> Option<String> {
    let mut parts = vec![];
    if !author.is_empty() {
        parts.push(format!("From {author}"));
    }
    if !tags.is_empty() {
        parts.push(tags.join(", "));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// `segment` percent-encoded for a URL path, keeping only unreserved
/// characters, so it is also safe in HTML attributes and script strings.
fn encode_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// `text` escaped for HTML text and quoted attribute values.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            c => escaped.push(c),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use knife_core::{RecipeId, UserId};

    fn recipe(name: &str, author: &str) -> Recipe {
        Recipe {
            id: RecipeId::from("r1"),
            name: name.into(),
            simple_name: name.to_lowercase(),
            author: author.into(),
            directions: "Secret directions".into(),
            information: String::new(),
            requirements: Default::default(),
            dependencies: Default::default(),
            tags: Default::default(),
            classification: Default::default(),
            created_by: UserId::from("alice"),
            updated_by: UserId::from("alice"),
        }
    }

    #[test]
    fn previews_name_and_author() {
        let page = page("r1", Some(&recipe("Tarte tatin", "Grandma")), &[]);
        assert!(page.contains("<title>Tarte tatin</title>"));
        assert!(page.contains(r#"<meta property="og:title" content="Tarte tatin">"#));
        assert!(page.contains(r#"<meta property="og:description" content="From Grandma">"#));
        assert!(page.contains(r#"location.replace("/recipes/r1")"#));
        assert!(!page.contains("Secret"));
    }

    #[test]
    fn no_description_without_author() {
        let page = page("r1", Some(&recipe("Tarte tatin", "")), &[]);
        assert!(page.contains("og:title"));
        assert!(!page.contains("description"));
    }

    fn label(simple_name: &str, name: &str, recipe_count: u32) -> Label {
        Label {
            simple_name: simple_name.into(),
            name: name.into(),
            recipe_count,
        }
    }

    #[test]
    fn previews_tags_by_display_name() {
        let mut tarte = recipe("Tarte tatin", "Grandma");
        tarte.tags = ["francais", "dessert", "unlabelled"]
            .map(String::from)
            .into();
        let labels = [
            label("dessert", "Dessert", 3),
            label("francais", "Français", 9),
            label("italien", "Italien", 5),
        ];
        let page = page("r1", Some(&tarte), &labels);
        assert!(page.contains(
            r#"<meta property="og:description" content="From Grandma · Français, Dessert, unlabelled">"#
        ));
        assert!(page.contains(r#"<meta property="article:tag" content="Français">"#));
        assert!(!page.contains("Italien"));
    }

    #[test]
    fn tags_without_author() {
        let mut tarte = recipe("Tarte tatin", "");
        tarte.tags = ["dessert".to_owned()].into();
        let page = page("r1", Some(&tarte), &[label("dessert", "Dessert", 3)]);
        assert!(page.contains(r#"<meta property="og:description" content="Dessert">"#));
    }

    #[test]
    fn missing_recipe_still_sends_on() {
        let page = page("gone", None, &[]);
        assert!(page.contains("<title>knife</title>"));
        assert!(!page.contains("og:"));
        assert!(page.contains(r#"location.replace("/recipes/gone")"#));
    }

    #[test]
    fn escapes_the_recipe() {
        let page = page("r1", Some(&recipe(r#"Fish & "chips" <b>"#, "Tom's")), &[]);
        assert!(page.contains("<title>Fish &amp; &quot;chips&quot; &lt;b&gt;</title>"));
        assert!(page.contains(r#"content="From Tom&#39;s""#));
        assert!(!page.contains("<b>"));
    }

    #[test]
    fn encodes_the_id() {
        let page = page(r#"x");alert(1)//<"#, None, &[]);
        assert!(page.contains(r#"location.replace("/recipes/x%22%29%3Balert%281%29%2F%2F%3C")"#));
    }
}
