use std::fmt;
use std::sync::Arc;

use laravel::db::{self, Builder, Condition, IntoExpr, Value, Values, col};
use laravel::hash;
use laravel::http::{IntoResponse, Redirect, Request, Response};
use laravel::model::{Column as ModelColumn, Model};
use laravel::str::Str;
use laravel::validation::{InvalidInput, Rule, Rules};
use laravel::view::view;
use serde_json::{Map, Value as Json};

use crate::fields::{Choice, Column, Field, Filter, Kind, decode};
use crate::handlers::{Site, layout};
use crate::pages::{DeletePage, FieldView, FilterView, FormPage, Header, IndexPage, OptionView, ResourceInfo, Row};
use crate::panel::{Action, BoxFuture, Panel};
use crate::values;

/// Decides whether the request's user may perform an action, on a record for update and delete.
type Can<M> =
    Arc<dyn for<'a> Fn(&'a Request, Action, Option<&'a M>) -> BoxFuture<'a, laravel::Result<bool>> + Send + Sync>;

/// Scopes the resource's queries.
type Scope = Arc<dyn Fn(Builder) -> Builder + Send + Sync>;

/// Starts a query of `M`'s table on `M`'s connection.
pub(crate) fn table<M: Model>() -> Builder {
    let query = db::table(M::META.table);
    match M::META.connection {
        Some(connection) => query.connection(connection),
        None => query,
    }
}

/// Describes how the panel manages the records of model `M`.
///
/// ```ignore
/// Resource::<Post>::new()
///     .column(Column::new(Post::title).sortable().searchable())
///     .field(Field::text(Post::title).required())
///     .filter(Filter::boolean(Post::published))
///     .sort_by_desc(Post::created_at)
/// ```
pub struct Resource<M: Model> {
    slug: String,
    label: String,
    singular_label: String,
    title_column: Option<&'static str>,
    columns: Vec<Column<M>>,
    fields: Vec<Field<M>>,
    filters: Vec<Filter<M>>,
    sort: Option<(&'static str, bool)>,
    per_page: Option<u64>,
    scope: Option<Scope>,
    can: Option<Can<M>>,
}

impl<M: Model> fmt::Debug for Resource<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Resource")
            .field("slug", &self.slug)
            .field("columns", &self.columns)
            .field("fields", &self.fields)
            .finish_non_exhaustive()
    }
}

impl<M: Model> Default for Resource<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M: Model> Resource<M> {
    /// Returns a resource named after `M`: the slug is its table in kebab case (`blog-posts`), and
    /// the labels are `Blog Posts` and `Blog Post`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            slug: M::META.table.kebab(),
            label: M::META.table.headline(),
            singular_label: M::META.name.headline(),
            title_column: None,
            columns: Vec::new(),
            fields: Vec::new(),
            filters: Vec::new(),
            sort: None,
            per_page: None,
            scope: None,
            can: None,
        }
    }

    /// Sets the URL segment.
    #[must_use]
    pub fn slug(mut self, slug: impl Into<String>) -> Self {
        self.slug = slug.into();
        self
    }

    /// Sets the plural label shown in the navigation and headings.
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Sets the label of one record, as in "Post created.".
    #[must_use]
    pub fn singular_label(mut self, label: impl Into<String>) -> Self {
        self.singular_label = label.into();
        self
    }

    /// Names a record on the delete page and the edit page's heading. It is the first of `name`,
    /// `title`, `label`, or `email` that `M` has, or its key, unless set.
    #[must_use]
    pub fn title<T>(mut self, column: ModelColumn<M, T>) -> Self {
        self.title_column = Some(column.name());
        self
    }

    /// Adds an index column. Unless you add any, the table shows the key and the title column.
    #[must_use]
    pub fn column(mut self, column: Column<M>) -> Self {
        self.columns.push(column);
        self
    }

    /// Adds a form field. Only these columns can be written from the panel.
    #[must_use]
    pub fn field(mut self, field: Field<M>) -> Self {
        self.fields.push(field);
        self
    }

    /// Adds an index filter.
    #[must_use]
    pub fn filter(mut self, filter: Filter<M>) -> Self {
        self.filters.push(filter);
        self
    }

    /// Sorts the index by `column`, ascending, until the user picks a sort.
    #[must_use]
    pub fn sort_by<T>(mut self, column: ModelColumn<M, T>) -> Self {
        self.sort = Some((column.name(), false));
        self
    }

    /// Sorts the index by `column`, descending, until the user picks a sort. Unless a sort is set,
    /// the newest keys come first.
    #[must_use]
    pub fn sort_by_desc<T>(mut self, column: ModelColumn<M, T>) -> Self {
        self.sort = Some((column.name(), true));
        self
    }

    /// Sets the rows per page. It is `ADMIN_PER_PAGE` unless set.
    #[must_use]
    pub const fn per_page(mut self, per_page: u64) -> Self {
        self.per_page = Some(per_page);
        self
    }

    /// Scopes every query the panel runs for the resource, such as one that hides archived records.
    /// Records outside the scope can't be edited or deleted from the panel either.
    #[must_use]
    pub fn scope(mut self, scope: impl Fn(Builder) -> Builder + Send + Sync + 'static) -> Self {
        self.scope = Some(Arc::new(scope));
        self
    }

    /// Decides whether the request's user may perform an action: `Ok(true)` allows, `Ok(false)`
    /// denies with a `403`. Unless set, everyone who passes the panel's gate may do everything.
    ///
    /// ```ignore
    /// .can(|request, action, post| Box::pin(async move {
    ///     match (action, post) {
    ///         (Action::Delete, Some(post)) => request.can(PostPolicy::delete, post).await,
    ///         _ => Ok(true),
    ///     }
    /// }))
    /// ```
    #[must_use]
    pub fn can<F>(mut self, can: F) -> Self
    where
        F: for<'a> Fn(&'a Request, Action, Option<&'a M>) -> BoxFuture<'a, laravel::Result<bool>>
            + Send
            + Sync
            + 'static,
    {
        self.can = Some(Arc::new(can));
        self
    }

    fn title_name(&self) -> &'static str {
        self.title_column.unwrap_or_else(|| {
            ["name", "title", "label", "email"]
                .into_iter()
                .find(|name| values::has_column::<M>(name))
                .unwrap_or(M::META.key.name())
        })
    }

    fn columns(&self) -> Vec<(&'static str, String, bool, bool)> {
        if self.columns.is_empty() {
            let key = M::META.key.name();
            let mut columns = vec![(key, "ID".to_owned(), true, false)];
            let title = self.title_name();
            if title != key {
                columns.push((title, title.headline(), true, true));
            }
            return columns;
        }
        self.columns
            .iter()
            .map(|c| (c.name, c.label.clone(), c.sortable, c.searchable))
            .collect()
    }

    fn query(&self) -> Builder {
        let query = table::<M>();
        match &self.scope {
            Some(scope) => scope(query),
            None => query,
        }
    }

    async fn allows(&self, request: &Request, action: Action, record: Option<&M>) -> laravel::Result<bool> {
        match &self.can {
            Some(can) => can(request, action, record).await,
            None => Ok(true),
        }
    }

    async fn authorize(&self, request: &Request, action: Action, record: Option<&M>) -> laravel::Result<()> {
        if self.allows(request, action, record).await? {
            Ok(())
        } else {
            Err(laravel::abort(403))
        }
    }

    async fn find(&self, id: &str) -> laravel::Result<M> {
        let key = decode::<M::Key>(&Json::String(id.to_owned())).ok_or_else(|| laravel::abort(404))?;
        self.query()
            .filter(col(M::META.key.name()).eq(key))
            .first::<M>()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    fn key_of(record: &M) -> String {
        values::column_text(record, M::META.key.name())
    }

    fn record_url(&self, site: &Site, record: &M, suffix: &str) -> String {
        format!(
            "{}/{}{suffix}",
            self.info(&site.base).index_url,
            values::encode_segment(&Self::key_of(record))
        )
    }

    async fn index_page(&self, site: &Site, panel: &Panel, request: &Request) -> laravel::Result<Response> {
        self.authorize(request, Action::View, None).await?;
        let info = self.info(&site.base);
        let query = values::parse_query(request.uri().query());
        let get = |name: &str| {
            query
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        let columns = self.columns();
        let mut builder = self.query();

        let search = get("search").trim().to_owned();
        let searchable: Vec<&str> = columns.iter().filter(|c| c.3).map(|c| c.0).collect();
        if !search.is_empty() {
            let condition = searchable
                .iter()
                .map(|name| col(name).contains(&search))
                .reduce(|any: Condition, next| any | next);
            if let Some(condition) = condition {
                builder = builder.filter(condition);
            }
        }

        let mut filters = Vec::new();
        for filter in &self.filters {
            let mut chosen = get(&filter.param());
            if !chosen.is_empty() {
                match (filter.convert)(Json::String(chosen.clone())) {
                    Some(value) => builder = builder.filter(col(filter.name).eq(value)),
                    None => chosen.clear(),
                }
            }
            filters.push(FilterView {
                param: filter.param(),
                label: filter.label.clone(),
                options: filter
                    .choices
                    .iter()
                    .map(|c| OptionView {
                        value: c.value.clone(),
                        label: c.label.clone(),
                        selected: c.value == chosen,
                    })
                    .collect(),
            });
        }

        let (default_sort, default_desc) = self.sort.unwrap_or((M::META.key.name(), true));
        let requested = get("sort");
        let (sort, desc) = match columns.iter().find(|c| c.2 && c.0 == requested) {
            Some(column) => (column.0, get("direction") == "desc"),
            None => (default_sort, default_desc),
        };
        builder = builder.order_by(if desc { col(sort).desc() } else { col(sort).asc() });
        if sort != M::META.key.name() {
            builder = builder.order_by(col(M::META.key.name()).asc());
        }

        let per_page = self.per_page.unwrap_or(site.per_page).max(1);
        let paginator = builder.paginate::<M>(per_page).await?.with_query_string();

        let mut related = Vec::new();
        for (name, ..) in &columns {
            let field = self.fields.iter().find(|f| f.name == *name);
            let formatted = self.columns.iter().any(|c| c.name == *name && c.format.is_some());
            related.push(match field.and_then(|f| f.relation.as_ref()) {
                Some(relation) if !formatted => Some((relation.choices)().await?),
                _ => None,
            });
        }

        let mut rows = Vec::new();
        for record in paginator.items() {
            let mut cells = Vec::new();
            for (index, (name, ..)) in columns.iter().enumerate() {
                cells.push(self.cell(record, name, related[index].as_deref()));
            }
            rows.push(Row {
                key: Self::key_of(record),
                cells,
                edit_url: self.record_url(site, record, "/edit"),
                delete_url: self.record_url(site, record, "/delete"),
                can_update: self.allows(request, Action::Update, Some(record)).await?,
                can_delete: self.allows(request, Action::Delete, Some(record)).await?,
            });
        }
        let mut rows = rows.into_iter();
        let page = paginator.map(|_| rows.next());

        let headers = columns
            .iter()
            .map(|(name, label, sortable, _)| {
                let sorted = *name == sort;
                let mut pairs: Vec<(String, String)> = query
                    .iter()
                    .filter(|(key, _)| !["sort", "direction", "page"].contains(&key.as_str()))
                    .cloned()
                    .collect();
                pairs.push(("sort".into(), (*name).into()));
                pairs.push(("direction".into(), if sorted && !desc { "desc" } else { "asc" }.into()));
                Header {
                    label: label.clone(),
                    sortable: *sortable,
                    sort_url: format!("{}?{}", info.index_url, values::encode_query(&pairs)),
                    sorted,
                    descending: sorted && desc,
                }
            })
            .collect();

        let page = IndexPage {
            layout: layout(site, panel, request, &info.label, &self.slug).await?,
            search,
            searchable: !searchable.is_empty(),
            filters,
            sort: if requested.is_empty() {
                String::new()
            } else {
                sort.to_owned()
            },
            direction: if requested.is_empty() {
                String::new()
            } else if desc {
                "desc".into()
            } else {
                "asc".into()
            },
            headers,
            page: serde_json::to_value(&page).map_err(|error| laravel::abort_with(500, error.to_string()))?,
            can_create: self.allows(request, Action::Create, None).await?,
            create_url: format!("{}/create", info.index_url),
            reset_url: info.index_url.clone(),
            resource: info,
        };

        Ok(view("admin::index", page).into_response())
    }

    fn cell(&self, record: &M, name: &str, related: Option<&[Choice]>) -> String {
        let value = values::column_value(record, name).unwrap_or(Value::Text(None));
        if let Some(format) = self
            .columns
            .iter()
            .find(|c| c.name == name)
            .and_then(|c| c.format.as_ref())
        {
            return format(&value);
        }
        let text = values::text(&value);
        if let Some(field) = self.fields.iter().find(|f| f.name == name) {
            let choices = related.unwrap_or(&field.choices);
            if let Some(label) = Choice::label_of(choices, &text) {
                return label.to_owned();
            }
            if field.kind == Kind::Password {
                return "••••••".into();
            }
        }
        values::display(&value)
    }

    async fn form_page(
        &self,
        site: &Site,
        panel: &Panel,
        request: &Request,
        record: Option<&M>,
    ) -> laravel::Result<Response> {
        let info = self.info(&site.base);
        let creating = record.is_none();
        let (title, action, method) = match record {
            None => (
                format!("Create {}", self.singular_label),
                info.index_url.clone(),
                "POST",
            ),
            Some(record) => (
                format!("Edit {}", self.record_title(record)),
                self.record_url(site, record, ""),
                "PUT",
            ),
        };

        let mut fields = Vec::new();
        for field in self.fields.iter().filter(|f| f.shown_on(creating)) {
            let value = match record {
                Some(record) => values::column_value(record, field.name)
                    .map(|v| values::input(field.kind, &v))
                    .unwrap_or_default(),
                None => field.default.clone().unwrap_or_default(),
            };
            let choices = match &field.relation {
                Some(relation) => (relation.choices)().await?,
                None => field.choices.clone(),
            };
            fields.push(FieldView {
                name: field.name.to_owned(),
                label: field.label.clone(),
                input: field.kind.input().to_owned(),
                checked: field.kind == Kind::Boolean && matches!(value.as_str(), "1" | "true"),
                options: choices
                    .iter()
                    .map(|c| OptionView {
                        value: c.value.clone(),
                        label: c.label.clone(),
                        selected: c.value == value,
                    })
                    .collect(),
                value: if field.kind == Kind::Password {
                    String::new()
                } else {
                    value
                },
                required: field.required && (creating || field.kind != Kind::Password),
                help: field.help.clone(),
                placeholder: field.placeholder.clone(),
            });
        }

        let page = FormPage {
            layout: layout(site, panel, request, &title, &self.slug).await?,
            creating,
            action,
            method: method.to_owned(),
            cancel_url: info.index_url.clone(),
            resource: info,
            fields,
        };

        Ok(view("admin::form", page).into_response())
    }

    fn record_title(&self, record: &M) -> String {
        let title = values::column_display(record, self.title_name());
        if title.is_empty() {
            format!("{} {}", self.singular_label, Self::key_of(record))
        } else {
            title
        }
    }

    /// Builds the form's rules: each field's own, plus those its kind needs.
    fn rules(&self, record: Option<&M>) -> Rules {
        let creating = record.is_none();
        let ignore = record.and_then(|record| values::column_value(record, M::META.key.name()));
        let mut rules = Rules::new();
        for field in self.fields.iter().filter(|f| f.shown_on(creating)) {
            let mut list = Vec::new();
            if field.required && (creating || field.kind != Kind::Password) {
                list.push(Rule::required());
            }
            match field.kind {
                Kind::Email => list.push(Rule::email()),
                Kind::Select => list.push(Rule::one_of(field.choices.iter().map(|c| c.value.clone()))),
                Kind::Date => list.push(Rule::date()),
                Kind::DateTime => list.extend(Rule::date_format(["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S"]).ok()),
                Kind::BelongsTo => list.extend(field.relation.as_ref().map(|r| r.exists.clone())),
                _ => {}
            }
            if field.unique {
                list.extend(field.unique_rule.as_ref().map(|unique| unique(ignore.clone())));
            }
            list.extend(field.rules.iter().cloned());
            list.extend(
                if creating {
                    &field.creation_rules
                } else {
                    &field.update_rules
                }
                .iter()
                .cloned(),
            );
            rules = rules.field(field.name, list).label(field.name, field.label.clone());
        }
        rules
    }

    /// Validates the request's input and turns it into column values.
    async fn values(&self, request: &Request, record: Option<&M>) -> laravel::Result<Values> {
        let input: Map<String, Json> = request.parse()?;
        self.rules(record).validate(&input).await?;

        let creating = record.is_none();
        let mut values = Values::new();
        let mut errors = InvalidInput::new();
        for field in self.fields.iter().filter(|f| f.shown_on(creating)) {
            let raw = input.get(field.name).cloned().unwrap_or(Json::Null);
            let raw = match field.kind {
                Kind::Password => {
                    if let Some(password) = raw.as_str().filter(|p| !p.is_empty()) {
                        values = values.set(field.name, hash::make(password).await?);
                    }
                    continue;
                }
                Kind::Boolean => Json::Bool(match &raw {
                    Json::Bool(checked) => *checked,
                    Json::String(text) => matches!(text.as_str(), "1" | "on" | "true" | "yes"),
                    _ => false,
                }),
                Kind::DateTime => match raw.as_str() {
                    Some(text) if text.len() == 16 => Json::String(format!("{text}:00Z")),
                    Some(text) if text.len() == 19 => Json::String(format!("{text}Z")),
                    _ => raw,
                },
                _ => raw,
            };
            let missing = raw.is_null();
            match (field.convert)(raw) {
                Some(value) => values = values.set(field.name, value),
                None if missing => {
                    errors.add(field.name, format!("The {} field is required.", field.label));
                }
                None => {
                    errors.add(field.name, format!("The {} field is invalid.", field.label));
                }
            }
        }
        if !errors.is_empty() {
            return Err(errors.into());
        }

        let now = laravel::now();
        if let Some(stamp) = M::META.created_at.as_ref().filter(|_| creating) {
            values = values.set(stamp.name, now.clone());
        }
        if let Some(stamp) = M::META.updated_at.as_ref() {
            values = values.set(stamp.name, now);
        }
        Ok(values)
    }

    fn redirect(&self, site: &Site, message: &str) -> Response {
        Redirect::to(self.info(&site.base).index_url)
            .with(crate::FLASH_KEY, format!("{} {message}.", self.singular_label))
            .into_response()
    }
}

/// The type-erased side of a [`Resource`], which the panel's handlers call.
pub(crate) trait DynResource: Send + Sync {
    fn slug(&self) -> &str;
    fn info(&self, base: &str) -> ResourceInfo;
    fn check(&self) -> Result<(), String>;
    fn count(&self) -> BoxFuture<'_, laravel::Result<u64>>;
    fn allowed<'a>(&'a self, request: &'a Request, action: Action) -> BoxFuture<'a, laravel::Result<bool>>;
    fn index<'a>(&'a self, site: &'a Site, panel: &'a Panel, request: &'a Request) -> Page<'a>;
    fn create<'a>(&'a self, site: &'a Site, panel: &'a Panel, request: &'a Request) -> Page<'a>;
    fn store<'a>(&'a self, site: &'a Site, request: &'a Request) -> Page<'a>;
    fn edit<'a>(&'a self, site: &'a Site, panel: &'a Panel, request: &'a Request, id: &'a str) -> Page<'a>;
    fn update<'a>(&'a self, site: &'a Site, request: &'a Request, id: &'a str) -> Page<'a>;
    fn confirm_delete<'a>(&'a self, site: &'a Site, panel: &'a Panel, request: &'a Request, id: &'a str) -> Page<'a>;
    fn destroy<'a>(&'a self, site: &'a Site, request: &'a Request, id: &'a str) -> Page<'a>;
}

/// A page handler's future.
pub(crate) type Page<'a> = BoxFuture<'a, laravel::Result<Response>>;

impl<M: Model> DynResource for Resource<M> {
    fn slug(&self) -> &str {
        &self.slug
    }

    fn info(&self, base: &str) -> ResourceInfo {
        ResourceInfo {
            slug: self.slug.clone(),
            label: self.label.clone(),
            singular_label: self.singular_label.clone(),
            index_url: format!("{base}/{}", self.slug),
        }
    }

    fn check(&self) -> Result<(), String> {
        let name = M::META.name;
        if self.slug.is_empty() || self.slug.contains(['/', '?', '#', '%', ' ']) {
            return Err(format!("the slug `{}` of {name} can't be a URL segment", self.slug));
        }
        let mut names: Vec<&str> = self.columns.iter().map(|c| c.name).collect();
        names.extend(self.filters.iter().map(|f| f.name));
        if let Some((sort, _)) = self.sort {
            names.push(sort);
        }
        for column in names {
            if !values::has_column::<M>(column) {
                return Err(format!("{name} has no column `{column}`"));
            }
        }
        for field in &self.fields {
            if field.name == M::META.key.name() {
                return Err(format!(
                    "the field `{}` of {name} is its key, which the database sets",
                    field.name
                ));
            }
            if field.kind == Kind::Select && field.choices.is_empty() {
                return Err(format!("the select field `{}` of {name} has no choices", field.name));
            }
            if self.fields.iter().filter(|other| other.name == field.name).count() > 1 {
                return Err(format!("two fields of {name} edit the column `{}`", field.name));
            }
        }
        Ok(())
    }

    fn count(&self) -> BoxFuture<'_, laravel::Result<u64>> {
        Box::pin(async move { self.query().count().await })
    }

    fn allowed<'a>(&'a self, request: &'a Request, action: Action) -> BoxFuture<'a, laravel::Result<bool>> {
        Box::pin(self.allows(request, action, None))
    }

    fn index<'a>(&'a self, site: &'a Site, panel: &'a Panel, request: &'a Request) -> Page<'a> {
        Box::pin(self.index_page(site, panel, request))
    }

    fn create<'a>(&'a self, site: &'a Site, panel: &'a Panel, request: &'a Request) -> Page<'a> {
        Box::pin(async move {
            self.authorize(request, Action::Create, None).await?;
            self.form_page(site, panel, request, None).await
        })
    }

    fn store<'a>(&'a self, site: &'a Site, request: &'a Request) -> Page<'a> {
        Box::pin(async move {
            self.authorize(request, Action::Create, None).await?;
            let values = self.values(request, None).await?;
            table::<M>().insert(values).await?;
            Ok(self.redirect(site, "created"))
        })
    }

    fn edit<'a>(&'a self, site: &'a Site, panel: &'a Panel, request: &'a Request, id: &'a str) -> Page<'a> {
        Box::pin(async move {
            let record = self.find(id).await?;
            self.authorize(request, Action::Update, Some(&record)).await?;
            self.form_page(site, panel, request, Some(&record)).await
        })
    }

    fn update<'a>(&'a self, site: &'a Site, request: &'a Request, id: &'a str) -> Page<'a> {
        Box::pin(async move {
            let record = self.find(id).await?;
            self.authorize(request, Action::Update, Some(&record)).await?;
            let values = self.values(request, Some(&record)).await?;
            let key = values::column_value(&record, M::META.key.name()).unwrap_or(Value::Text(None));
            table::<M>()
                .filter(col(M::META.key.name()).eq(key.into_expr()))
                .update(values)
                .await?;
            Ok(self.redirect(site, "updated"))
        })
    }

    fn confirm_delete<'a>(&'a self, site: &'a Site, panel: &'a Panel, request: &'a Request, id: &'a str) -> Page<'a> {
        Box::pin(async move {
            let record = self.find(id).await?;
            self.authorize(request, Action::Delete, Some(&record)).await?;
            let info = self.info(&site.base);
            let record_title = self.record_title(&record);
            let page = DeletePage {
                layout: layout(site, panel, request, &format!("Delete {record_title}"), &self.slug).await?,
                record_title,
                action: self.record_url(site, &record, ""),
                cancel_url: info.index_url.clone(),
                resource: info,
            };
            Ok(view("admin::delete", page).into_response())
        })
    }

    fn destroy<'a>(&'a self, site: &'a Site, request: &'a Request, id: &'a str) -> Page<'a> {
        Box::pin(async move {
            let record = self.find(id).await?;
            self.authorize(request, Action::Delete, Some(&record)).await?;
            let key = values::column_value(&record, M::META.key.name()).unwrap_or(Value::Text(None));
            table::<M>()
                .filter(col(M::META.key.name()).eq(key.into_expr()))
                .delete()
                .await?;
            Ok(self.redirect(site, "deleted"))
        })
    }
}
