//! The data each admin view receives. If you override a view by placing a copy in
//! `resources/views/vendor/admin/`, read these fields. Every page flattens [`Layout`], which
//! `admin::layout` reads.

use serde::Serialize;

/// What the layout needs on every page.
#[derive(Debug, Clone, Serialize)]
pub struct Layout {
    /// The panel's title, from `ADMIN_TITLE`.
    pub title: String,
    /// The current page's title.
    pub page_title: String,
    /// Links to the dashboard.
    pub home_url: String,
    /// The resources the user may view.
    pub navigation: Vec<NavItem>,
}

/// One link of the navigation.
#[derive(Debug, Clone, Serialize)]
pub struct NavItem {
    /// The resource's plural label.
    pub label: String,
    /// Its index page.
    pub url: String,
    /// Whether the current page belongs to the resource.
    pub active: bool,
}

/// Names a resource.
#[derive(Debug, Clone, Serialize)]
pub struct ResourceInfo {
    /// The URL segment, such as `posts`.
    pub slug: String,
    /// The plural label, such as `Posts`.
    pub label: String,
    /// The singular label, such as `Post`.
    pub singular_label: String,
    /// The index page's URL path.
    pub index_url: String,
}

/// The data of `admin::dashboard`.
#[derive(Debug, Clone, Serialize)]
pub struct DashboardPage {
    /// The layout.
    #[serde(flatten)]
    pub layout: Layout,
    /// A card for each resource the user may view.
    pub cards: Vec<Card>,
}

/// One resource on the dashboard.
#[derive(Debug, Clone, Serialize)]
pub struct Card {
    /// The resource's plural label.
    pub label: String,
    /// How many records it has.
    pub count: u64,
    /// Its index page.
    pub url: String,
}

/// The data of `admin::index`.
#[derive(Debug, Clone, Serialize)]
pub struct IndexPage {
    /// The layout.
    #[serde(flatten)]
    pub layout: Layout,
    /// The resource.
    pub resource: ResourceInfo,
    /// The current search text.
    pub search: String,
    /// Whether the resource has searchable columns.
    pub searchable: bool,
    /// The filters with the current choices.
    pub filters: Vec<FilterView>,
    /// The sort the user picked, kept by the search form, or empty.
    pub sort: String,
    /// `asc` or `desc` when the user picked a sort, or empty.
    pub direction: String,
    /// The table's headings.
    pub headers: Vec<Header>,
    /// The page of rows, serialized as a paginator: `data` holds the [`Row`]s, beside `total`,
    /// `from`, `to`, `last_page`, and `links` (each with `url`, `label`, and `active`).
    pub page: serde_json::Value,
    /// Whether the user may create records.
    pub can_create: bool,
    /// The create page.
    pub create_url: String,
    /// The index page without search, filters, or sort.
    pub reset_url: String,
}

/// A filter on the index page.
#[derive(Debug, Clone, Serialize)]
pub struct FilterView {
    /// The query string parameter, such as `filter[status]`.
    pub param: String,
    /// The filter's label.
    pub label: String,
    /// Its choices.
    pub options: Vec<OptionView>,
}

/// One option of a select input or a filter.
#[derive(Debug, Clone, Serialize)]
pub struct OptionView {
    /// The submitted value.
    pub value: String,
    /// The text shown.
    pub label: String,
    /// Whether it is the current choice.
    pub selected: bool,
}

/// One heading of the index table.
#[derive(Debug, Clone, Serialize)]
pub struct Header {
    /// The heading's text.
    pub label: String,
    /// Whether the column is sortable.
    pub sortable: bool,
    /// Sorts by the column, ascending, or descending when already sorted ascending by it.
    pub sort_url: String,
    /// Whether the table is sorted by the column.
    pub sorted: bool,
    /// Whether that sort is descending.
    pub descending: bool,
}

/// One record in the index table.
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    /// The record's key.
    pub key: String,
    /// The formatted cells, one per column.
    pub cells: Vec<String>,
    /// The edit page.
    pub edit_url: String,
    /// The delete confirmation page.
    pub delete_url: String,
    /// Whether the user may update the record.
    pub can_update: bool,
    /// Whether the user may delete the record.
    pub can_delete: bool,
}

/// The data of `admin::form`, which serves both the create and the edit form.
#[derive(Debug, Clone, Serialize)]
pub struct FormPage {
    /// The layout.
    #[serde(flatten)]
    pub layout: Layout,
    /// The resource.
    pub resource: ResourceInfo,
    /// Whether this is the create form.
    pub creating: bool,
    /// Where the form submits.
    pub action: String,
    /// `POST`, or `PUT` for the edit form's `_method` field.
    pub method: String,
    /// Where Cancel goes.
    pub cancel_url: String,
    /// The inputs.
    pub fields: Vec<FieldView>,
}

/// One input of a form.
#[derive(Debug, Clone, Serialize)]
pub struct FieldView {
    /// The input's name: the column.
    pub name: String,
    /// The label.
    pub label: String,
    /// The input type: `text`, `textarea`, `number`, `email`, `password`, `select`, `checkbox`,
    /// `date`, or `datetime-local`.
    pub input: String,
    /// The current value as the input shows it. Views pass it to `old` as the fallback.
    pub value: String,
    /// Whether a checkbox is checked.
    pub checked: bool,
    /// The options of a select.
    pub options: Vec<OptionView>,
    /// Whether the input is required.
    pub required: bool,
    /// A hint below the input.
    pub help: Option<String>,
    /// The placeholder.
    pub placeholder: Option<String>,
}

/// The data of `admin::delete`, the page that confirms a delete.
#[derive(Debug, Clone, Serialize)]
pub struct DeletePage {
    /// The layout.
    #[serde(flatten)]
    pub layout: Layout,
    /// The resource.
    pub resource: ResourceInfo,
    /// Names the record about to be deleted.
    pub record_title: String,
    /// Where the delete form submits.
    pub action: String,
    /// Where Cancel goes.
    pub cancel_url: String,
}
