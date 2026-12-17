# Admin for Laravel Rust

<!-- crenspire:header -->
![Laravel Rust 0.4](https://img.shields.io/badge/Laravel%20Rust-0.4-ff2d20) ![Rust 1.99+](https://img.shields.io/badge/rust-1.99%2B-dea584) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Also available for Laravel Go: [crenspire/laravel-go-admin](https://github.com/crenspire/laravel-go-admin).

<!-- crenspire:docs -->
**Documentation:** [crenspire.github.io/laravel-rust-admin](https://crenspire.github.io/laravel-rust-admin/)

`crenspire-admin` is a small, server-rendered admin panel for [Laravel Rust](https://laravel.com) applications, in the spirit of Filament and Nova, and the Rust counterpart of the Go package `github.com/crenspire/laravel-go-admin`. You describe each model as a resource in Rust (index columns, form fields, filters, validation rules) and the panel serves a dashboard plus an index, create, edit, and delete page for every resource.

There is no JavaScript build step and no inline script or style: pages are MiniJinja views, and one plain stylesheet is served from `/vendor/admin/admin.css`. The look is neutral and minimal, uses the system font stack, has responsive tables, and follows the visitor's dark mode setting.

> [!WARNING]
> This crate targets Laravel Rust 0.4 (`laravel-rust` 0.4), which is in beta. A framework release may break it until both reach 1.0.

## Installation

```shell
cargo add crenspire-admin
```

Until the crate is published on crates.io, add it from GitHub instead:

```shell
cargo add crenspire-admin --git https://github.com/crenspire/laravel-rust-admin
```

Register the provider and describe the panel in `src/app.rs`. Fields, columns, and filters take your model's typed columns, so a misspelled column fails to compile:

```rust
use crenspire_admin::{Action, AdminServiceProvider, Choice, Column, Field, Filter, Resource};
use laravel::validation::Rule;

Application::configure()
    .with_providers(|providers| {
        providers.add(
            AdminServiceProvider::new()
                .gate(AdminPolicy::access)
                .resource(
                    Resource::<Post>::new()
                        .column(Column::new(Post::title).sortable().searchable())
                        .column(Column::new(Post::user_id).label("Author"))
                        .field(Field::belongs_to(Post::user_id, User::id, User::name).label("Author").required())
                        .field(Field::text(Post::title).required().rules([Rule::max_length(255)]))
                        .field(Field::select(Post::status, Choice::list(&["draft", "published"])).required())
                        .field(Field::boolean(Post::published))
                        .filter(Filter::boolean(Post::published))
                        .sort_by_desc(Post::created_at),
                )
                .resource(
                    Resource::<User>::new()
                        .field(Field::text(User::name).required())
                        .field(Field::email(User::email).required().unique())
                        .field(Field::password(User::password).creation_rules([Rule::required(), Rule::min_length(8)])),
                ),
        );
    })
```

The panel needs a logged-in user, so your application must use a session guard (`with_auth`). The crate ships no tables or migrations.

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `ADMIN_PATH` | `/admin` | URL prefix of the panel. |
| `ADMIN_TITLE` | `Admin` | Name shown in the header and page titles. |
| `ADMIN_PER_PAGE` | `25` | Rows per index page, unless a resource sets `per_page`. |

Change them in code with `config.section_mut::<crenspire_admin::AdminConfig>()` in `with_config`. Booting fails when no gate is set, when a column, filter, or sort names a column the model doesn't have, when a select has no choices, or when two resources share a slug.

## Access

Every panel route runs `Authenticate` and then the `require_access` middleware, which checks the gate. `gate` takes a policy method without a record and checks it with `request.authorize`:

```rust
pub struct AdminPolicy;

#[policy]
impl AdminPolicy {
    pub fn access(user: &User) -> bool {
        user.is_admin
    }
}
```

For anything else, use `gate_with(|request| Box::pin(async move { ... }))`, returning `Ok(())` or an error such as `laravel::abort(403)`.

Each resource may authorize its actions (`Action::View`, `Create`, `Update`, `Delete`) with `can`, which receives the record for update and delete:

```rust
.can(|request, action, post| Box::pin(async move {
    match (action, post) {
        (Action::Update, Some(post)) => request.can(PostPolicy::update, post).await,
        (Action::Delete, Some(post)) => request.can(PostPolicy::delete, post).await,
        _ => Ok(true),
    }
}))
```

A resource the user may not view disappears from the dashboard and the navigation, and the edit and delete links hide per row. The handlers check the same answers, so a hidden link never protects an action on its own.

## Resources

| Method | Meaning |
| --- | --- |
| `slug`, `label`, `singular_label` | URL segment and names. Default to the table in kebab case (`blog-posts`), `Blog Posts`, and `Blog Post`. |
| `title(Post::title)` | Names a record in headings. Defaults to the first of `name`, `title`, `label`, `email`, or the key. |
| `column`, `field`, `filter` | Index columns, form fields, and filters. Only the fields' columns can be written. |
| `sort_by`, `sort_by_desc` | The default sort. Newest keys first unless set. |
| `per_page` | Rows per page. |
| `scope(|query| ...)` | Scopes every query (index, counts, edit, delete). |
| `can(...)` | Authorizes each action. |

### Columns

`Column::new(Post::title).sortable().searchable().label("Headline").format(|value| ...)`. Searchable columns match a substring, ignoring case. Only sortable columns can be sorted by, also through the query string. Unless `format` is set, timestamps show as `Dec 15, 2026 14:30`, booleans as Yes or No, select fields as their choice's label, and belongs-to fields as the related record's title.

### Fields

| Builder | Input |
| --- | --- |
| `Field::text`, `Field::textarea` | text, textarea |
| `Field::number` | number (integer, float, or decimal columns) |
| `Field::email` | email, adds `Rule::email()` |
| `Field::password(User::password)` | password for a `PasswordHash` column, hashed with `hash::make` |
| `Field::select(col, choices)` | select; the value must be one of the choices |
| `Field::boolean` | checkbox |
| `Field::date`, `Field::datetime` | date (`civil::Date`), datetime-local (`Timestamp`, UTC) |
| `Field::belongs_to(Post::user_id, User::id, User::name)` | select of related records, checked with `Rule::exists` |

Chain `label`, `required`, `rules([...])`, `creation_rules([...])`, `update_rules([...])`, `unique()` (ignores the record being edited), `help`, `placeholder`, `default_value`, `hide_on_create`, and `hide_on_update`. `Option` columns are nullable: an empty input stores `NULL`. A password left blank on the edit form keeps the current one. Failed validation redirects back with the errors and old input.

### Filters

`Filter::select(Post::status, choices)` and `Filter::boolean(Post::published)`. The chosen value travels as `filter[<column>]`, and pagination links keep it.

## Pages

| Method | Path | Handler |
| --- | --- | --- |
| GET | `/admin` | `crenspire_admin::dashboard` |
| GET | `/admin/{resource}` | `index` |
| GET | `/admin/{resource}/create` | `create` |
| POST | `/admin/{resource}` | `store` |
| GET | `/admin/{resource}/{id}/edit` | `edit` |
| PUT | `/admin/{resource}/{id}` | `update` |
| GET | `/admin/{resource}/{id}/delete` | `confirm_delete` |
| DELETE | `/admin/{resource}/{id}` | `destroy` |

Routes are in the `web` group, so they have sessions and CSRF protection. After a save the panel flashes a message under the session key `admin_status`.

## Customizing views and styles

Views are registered under the `admin` namespace: `admin::layout`, `admin::dashboard`, `admin::index`, `admin::form`, `admin::field`, and `admin::delete`. Override one by placing a copy at `resources/views/vendor/admin/<name>.html`; the data each receives is documented on `DashboardPage`, `IndexPage`, `FormPage`, `FieldView`, and `DeletePage`, and pages fill the layout's `content` block. Restyle the panel with your own `public/vendor/admin/admin.css`. The stylesheet link carries `csp_nonce()` when your middleware sets one.

## Writes

The panel writes rows through the query builder on the model's table (`db::table(M::META.table)`), setting `created_at` and `updated_at` itself. Model hooks and model events don't run for panel writes; see the roadmap.

## Testing

```shell
cargo test
```

The tests use SQLite in memory and cover the dashboard, index search, sorting, filters and pagination, creation with validation errors, password hashing, editing, deleting, access control, and the boot check.

## What's not included

- Relation managers (has-many, many-to-many); only belongs-to selects, listing at most 1,000 records without search.
- File uploads: there is no file field. Use the `crenspire-medialibrary` package from your own pages.
- Bulk actions, custom actions, soft-delete restore, and a read-only show page.
- Charts and dashboard widgets beyond record counts.
- Rich text, JSON, tag, and multi-select fields; time zones other than UTC; translations.

## Roadmap

- Writes through the model layer, so hooks and events run.
- Relation managers, a medialibrary-backed file field, bulk delete, searchable belongs-to selects, dashboard widgets.

## More packages

This package is one of crenspire's community packages for Laravel Rust. See them all at [github.com/crenspire](https://github.com/crenspire).

## License

MIT. See [LICENSE](LICENSE).
