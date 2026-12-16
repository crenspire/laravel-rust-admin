use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;

use laravel::db::{Expr, IntoExpr, Value};
use laravel::hash::PasswordHash;
use laravel::model::{Column as ModelColumn, Model};
use laravel::str::Str;
use laravel::validation::{DatabaseRules, Rule};
use serde::de::DeserializeOwned;

use crate::panel::BoxFuture;
use crate::values;

/// Turns submitted input into a column value, or `None` when it doesn't fit the column's type.
pub(crate) type Convert = Arc<dyn Fn(serde_json::Value) -> Option<Expr> + Send + Sync>;

/// Builds the `unique` rule for a column, ignoring the row with the given key.
type UniqueRule = Arc<dyn Fn(Option<Value<'static>>) -> Rule + Send + Sync>;

/// Loads the choices of a belongs-to select.
type LoadChoices = Arc<dyn Fn() -> BoxFuture<'static, laravel::Result<Vec<Choice>>> + Send + Sync>;

/// What a field edits, which decides its input and its built-in rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Text,
    Textarea,
    Number,
    Email,
    Password,
    Select,
    Boolean,
    Date,
    DateTime,
    BelongsTo,
}

impl Kind {
    /// The HTML input type, which the views switch on.
    pub(crate) const fn input(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Textarea => "textarea",
            Self::Number => "number",
            Self::Email => "email",
            Self::Password => "password",
            Self::Select | Self::BelongsTo => "select",
            Self::Boolean => "checkbox",
            Self::Date => "date",
            Self::DateTime => "datetime-local",
        }
    }
}

/// How many related records a belongs-to select lists.
pub const RELATION_OPTIONS_LIMIT: u64 = 1000;

/// One choice of a select field or a select filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The value the form submits, compared with the column's value as text.
    pub value: String,
    /// The text the user sees.
    pub label: String,
}

impl Choice {
    /// Returns a choice.
    #[must_use]
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }

    /// Returns a choice for each value, labelled with the value as a headline (`in_review` becomes
    /// `In Review`).
    #[must_use]
    pub fn list(values: &[&str]) -> Vec<Self> {
        values.iter().map(|value| Self::new(*value, value.headline())).collect()
    }

    /// Returns the label of the choice whose value is `value`.
    pub(crate) fn label_of<'a>(choices: &'a [Self], value: &str) -> Option<&'a str> {
        choices
            .iter()
            .find(|choice| choice.value == value)
            .map(|choice| choice.label.as_str())
    }
}

/// Decodes submitted input as `T`. Form text such as `"42"` is read as JSON too, so it fills an
/// integer column.
pub(crate) fn decode<T: DeserializeOwned>(input: &serde_json::Value) -> Option<T> {
    serde_json::from_value(input.clone()).ok().or_else(|| match input {
        serde_json::Value::String(text) => serde_json::from_str(text).ok(),
        _ => None,
    })
}

fn converter<T>() -> Convert
where
    T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
{
    Arc::new(|input| {
        decode::<T>(&input).map(|value| {
            let value: Value<'static> = value.into();
            value.into_expr()
        })
    })
}

/// One column of a resource's index table.
///
/// ```ignore
/// Column::new(Post::title).sortable().searchable()
/// ```
pub struct Column<M> {
    pub(crate) name: &'static str,
    pub(crate) label: String,
    pub(crate) sortable: bool,
    pub(crate) searchable: bool,
    pub(crate) format: Option<Arc<dyn Fn(&Value<'_>) -> String + Send + Sync>>,
    _model: PhantomData<fn() -> M>,
}

impl<M: Model> Column<M> {
    /// Shows `column`, labelled with its name as a headline.
    #[must_use]
    pub fn new<T>(column: ModelColumn<M, T>) -> Self {
        Self {
            name: column.name(),
            label: column.name().headline(),
            sortable: false,
            searchable: false,
            format: None,
            _model: PhantomData,
        }
    }

    /// Sets the heading.
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Lets the user sort the table by the column.
    #[must_use]
    pub const fn sortable(mut self) -> Self {
        self.sortable = true;
        self
    }

    /// Includes the column in the index page's search, which matches a substring, ignoring case.
    /// Use it on text columns.
    #[must_use]
    pub const fn searchable(mut self) -> Self {
        self.searchable = true;
        self
    }

    /// Formats the column's database value for its cell. Unless set, timestamps show as
    /// `Dec 15, 2026 14:30`, booleans as Yes or No, select fields as their choice's label, and
    /// belongs-to fields as the related record's title.
    #[must_use]
    pub fn format(mut self, format: impl Fn(&Value<'_>) -> String + Send + Sync + 'static) -> Self {
        self.format = Some(Arc::new(format));
        self
    }
}

impl<M> fmt::Debug for Column<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Column")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// The related records of a belongs-to field.
pub(crate) struct Relation {
    pub(crate) choices: LoadChoices,
    pub(crate) exists: Rule,
}

/// One input of a resource's create and edit forms.
///
/// Build fields from your model's typed columns, so a misspelled column fails to compile:
///
/// ```ignore
/// Field::text(Post::title).required().rules([Rule::max_length(255)])
/// Field::belongs_to(Post::user_id, User::id, User::name).label("Author")
/// Field::password(User::password).creation_rules([Rule::required(), Rule::min_length(8)])
/// ```
pub struct Field<M> {
    pub(crate) name: &'static str,
    pub(crate) label: String,
    pub(crate) kind: Kind,
    pub(crate) rules: Vec<Rule>,
    pub(crate) creation_rules: Vec<Rule>,
    pub(crate) update_rules: Vec<Rule>,
    pub(crate) required: bool,
    pub(crate) unique: bool,
    pub(crate) unique_rule: Option<UniqueRule>,
    pub(crate) choices: Vec<Choice>,
    pub(crate) help: Option<String>,
    pub(crate) placeholder: Option<String>,
    pub(crate) default: Option<String>,
    pub(crate) hide_on_create: bool,
    pub(crate) hide_on_update: bool,
    pub(crate) convert: Convert,
    pub(crate) relation: Option<Relation>,
    _model: PhantomData<fn() -> M>,
}

impl<M> fmt::Debug for Field<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Field")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl<M: Model> Field<M> {
    fn typed<T>(column: ModelColumn<M, T>, kind: Kind) -> Self
    where
        T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
    {
        let unique: UniqueRule = Arc::new(move |ignore| {
            let rule = Rule::unique(column);
            match ignore {
                Some(key) => rule.ignore(key).into(),
                None => rule.into(),
            }
        });

        Self {
            name: column.name(),
            label: column.name().headline(),
            kind,
            rules: Vec::new(),
            creation_rules: Vec::new(),
            update_rules: Vec::new(),
            required: false,
            unique: false,
            unique_rule: Some(unique),
            choices: Vec::new(),
            help: None,
            placeholder: None,
            default: None,
            hide_on_create: false,
            hide_on_update: false,
            convert: converter::<T>(),
            relation: None,
            _model: PhantomData,
        }
    }

    /// A single-line text input.
    #[must_use]
    pub fn text<T>(column: ModelColumn<M, T>) -> Self
    where
        T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
    {
        Self::typed(column, Kind::Text)
    }

    /// A multi-line text input.
    #[must_use]
    pub fn textarea<T>(column: ModelColumn<M, T>) -> Self
    where
        T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
    {
        Self::typed(column, Kind::Textarea)
    }

    /// A number input for an integer, float, or decimal column.
    #[must_use]
    pub fn number<T>(column: ModelColumn<M, T>) -> Self
    where
        T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
    {
        Self::typed(column, Kind::Number)
    }

    /// An email input. It adds `Rule::email()`.
    #[must_use]
    pub fn email<T>(column: ModelColumn<M, T>) -> Self
    where
        T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
    {
        Self::typed(column, Kind::Email)
    }

    /// A select menu of fixed choices. A value that isn't one of them fails validation, and the
    /// index table shows a choice's label in place of its value.
    #[must_use]
    pub fn select<T>(column: ModelColumn<M, T>, choices: Vec<Choice>) -> Self
    where
        T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
    {
        let mut field = Self::typed(column, Kind::Select);
        field.choices = choices;
        field
    }

    /// A checkbox for a `bool` column. An unchecked box stores `false`.
    #[must_use]
    pub fn boolean<T>(column: ModelColumn<M, T>) -> Self
    where
        T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
    {
        Self::typed(column, Kind::Boolean)
    }

    /// A date input for a `civil::Date` column.
    #[must_use]
    pub fn date<T>(column: ModelColumn<M, T>) -> Self
    where
        T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
    {
        Self::typed(column, Kind::Date)
    }

    /// A `datetime-local` input for a `Timestamp` column. Times are read and shown in UTC.
    #[must_use]
    pub fn datetime<T>(column: ModelColumn<M, T>) -> Self
    where
        T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
    {
        Self::typed(column, Kind::DateTime)
    }

    /// A password input for a `PasswordHash` column. The panel hashes what the user types with
    /// `hash::make`, never shows the stored hash, and keeps the current password when the edit
    /// form leaves the input blank.
    #[must_use]
    pub fn password(column: ModelColumn<M, PasswordHash>) -> Self {
        Self {
            name: column.name(),
            label: column.name().headline(),
            kind: Kind::Password,
            rules: Vec::new(),
            creation_rules: Vec::new(),
            update_rules: Vec::new(),
            required: false,
            unique: false,
            unique_rule: None,
            choices: Vec::new(),
            help: None,
            placeholder: None,
            default: None,
            hide_on_create: false,
            hide_on_update: false,
            convert: Arc::new(|_| None),
            relation: None,
            _model: PhantomData,
        }
    }

    /// A select menu of the records of model `R`, for a foreign key column. Each option shows the
    /// record's `title` column, and the panel checks that the chosen `key` exists. The menu lists
    /// at most [`RELATION_OPTIONS_LIMIT`] records, ordered by title.
    ///
    /// ```ignore
    /// Field::belongs_to(Post::user_id, User::id, User::name)
    /// ```
    #[must_use]
    pub fn belongs_to<T, R, K, L>(column: ModelColumn<M, T>, key: ModelColumn<R, K>, title: ModelColumn<R, L>) -> Self
    where
        T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
        R: Model,
        K: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
    {
        let key_name = key.name();
        let title_name = title.name();
        let choices: LoadChoices = Arc::new(move || {
            Box::pin(async move {
                let rows = crate::resource::table::<R>()
                    .order_by(title_name)
                    .limit(RELATION_OPTIONS_LIMIT)
                    .get::<R>()
                    .await?;
                Ok(rows
                    .iter()
                    .map(|row| {
                        let value = values::column_text(row, key_name);
                        let label = values::column_display(row, title_name);
                        Choice {
                            label: if label.is_empty() { value.clone() } else { label },
                            value,
                        }
                    })
                    .collect())
            })
        });

        let mut field = Self::typed(column, Kind::BelongsTo);
        field.label = column.name().trim_end_matches("_id").headline();
        field.relation = Some(Relation {
            choices,
            exists: Rule::exists(key).into(),
        });
        field
    }

    /// Sets the text beside the input and in validation messages.
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Adds rules that run on both forms. The panel adds the rules a field's kind needs by itself.
    #[must_use]
    pub fn rules(mut self, rules: impl IntoIterator<Item = Rule>) -> Self {
        self.rules.extend(rules);
        self
    }

    /// Adds rules that run only on the create form.
    #[must_use]
    pub fn creation_rules(mut self, rules: impl IntoIterator<Item = Rule>) -> Self {
        self.creation_rules.extend(rules);
        self
    }

    /// Adds rules that run only on the edit form.
    #[must_use]
    pub fn update_rules(mut self, rules: impl IntoIterator<Item = Rule>) -> Self {
        self.update_rules.extend(rules);
        self
    }

    /// Requires the field on both forms. For a password, only the create form requires it.
    #[must_use]
    pub const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// Checks that no other record has the same value, ignoring the record being edited.
    #[must_use]
    pub const fn unique(mut self) -> Self {
        self.unique = true;
        self
    }

    /// Sets a hint shown below the input.
    #[must_use]
    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// Sets the input's placeholder.
    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Sets the value the create form starts with, as the input shows it.
    #[must_use]
    pub fn default_value(mut self, value: impl Into<String>) -> Self {
        self.default = Some(value.into());
        self
    }

    /// Leaves the field off the create form.
    #[must_use]
    pub const fn hide_on_create(mut self) -> Self {
        self.hide_on_create = true;
        self
    }

    /// Leaves the field off the edit form.
    #[must_use]
    pub const fn hide_on_update(mut self) -> Self {
        self.hide_on_update = true;
        self
    }

    pub(crate) const fn shown_on(&self, creating: bool) -> bool {
        if creating {
            !self.hide_on_create
        } else {
            !self.hide_on_update
        }
    }
}

/// Narrows a resource's index page to the rows whose column equals the value the user picks. The
/// value travels in the query string as `filter[<column>]`.
pub struct Filter<M> {
    pub(crate) name: &'static str,
    pub(crate) label: String,
    pub(crate) choices: Vec<Choice>,
    pub(crate) convert: Convert,
    _model: PhantomData<fn() -> M>,
}

impl<M> fmt::Debug for Filter<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Filter")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl<M: Model> Filter<M> {
    /// Filters by one of `choices`.
    #[must_use]
    pub fn select<T>(column: ModelColumn<M, T>, choices: Vec<Choice>) -> Self
    where
        T: DeserializeOwned + Into<Value<'static>> + Send + Sync + 'static,
    {
        Self {
            name: column.name(),
            label: column.name().headline(),
            choices,
            convert: converter::<T>(),
            _model: PhantomData,
        }
    }

    /// Filters a `bool` column by Yes or No.
    #[must_use]
    pub fn boolean(column: ModelColumn<M, bool>) -> Self {
        Self {
            name: column.name(),
            label: column.name().headline(),
            choices: vec![Choice::new("1", "Yes"), Choice::new("0", "No")],
            convert: Arc::new(|input| match input.as_str() {
                Some("1") => Some(true.into_expr()),
                Some("0") => Some(false.into_expr()),
                _ => None,
            }),
            _model: PhantomData,
        }
    }

    /// Sets the filter's label.
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub(crate) fn param(&self) -> String {
        format!("filter[{}]", self.name)
    }
}
