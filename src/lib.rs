//! A lightweight, server-rendered admin panel for [Laravel Rust](https://laravel.com) applications,
//! in the spirit of Filament and Nova.
//!
//! Describe each model you want to manage as a [`Resource`] (its index columns, form fields,
//! filters, and validation rules), give the [`Panel`] a gate that decides who may use it, and
//! register [`AdminServiceProvider`]:
//!
//! ```ignore
//! use crenspire_admin::{AdminServiceProvider, Column, Field, Filter, Resource};
//! use laravel::validation::Rule;
//!
//! Application::configure().with_providers(|providers| {
//!     providers.add(
//!         AdminServiceProvider::new()
//!             .gate(AdminPolicy::access)
//!             .resource(
//!                 Resource::<Post>::new()
//!                     .column(Column::new(Post::title).sortable().searchable())
//!                     .field(Field::text(Post::title).required().rules([Rule::max_length(255)]))
//!                     .field(Field::boolean(Post::published))
//!                     .filter(Filter::boolean(Post::published)),
//!             ),
//!     );
//! })
//! ```
//!
//! The panel serves a dashboard and an index, create, edit, and delete page for each resource
//! under `ADMIN_PATH` (`/admin` unless set). Its views live in the `admin` view namespace, so an
//! application may override any of them, and its stylesheet is served from
//! `/vendor/admin/admin.css`.
//!
//! This crate targets Laravel Rust 0.4, which is in beta, and may break with framework releases.

#![deny(missing_docs)]

mod fields;
mod handlers;
mod pages;
mod panel;
mod resource;
mod values;

use laravel::auth::{Ability, Authenticatable};
use laravel::config::{Config, Env, Section};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::http::Request;
use laravel::model::Model;

pub use crate::fields::{Choice, Column, Field, Filter, RELATION_OPTIONS_LIMIT};
pub use crate::handlers::{confirm_delete, create, dashboard, destroy, edit, index, require_access, store, update};
pub use crate::pages::{
    Card, DashboardPage, DeletePage, FieldView, FilterView, FormPage, Header, Layout, NavItem, OptionView,
    ResourceInfo, Row,
};
pub use crate::panel::{Action, BoxFuture, Panel};
pub use crate::resource::Resource;

/// The view and asset namespace of the crate: views are `admin::index` and friends, and assets are
/// served from `/vendor/admin/`.
pub const NAMESPACE: &str = "admin";

/// The session key under which the panel flashes its status messages, such as "Post created.".
pub const FLASH_KEY: &str = "admin_status";

/// The panel's settings, read from the environment.
///
/// Override them in `with_config` with `config.section_mut::<AdminConfig>()`.
#[derive(Debug, Clone, Section)]
pub struct AdminConfig {
    /// The URL prefix of the panel.
    #[env("ADMIN_PATH", default = "/admin")]
    pub path: String,
    /// The panel's name, shown in the header and page titles.
    #[env("ADMIN_TITLE", default = "Admin")]
    pub title: String,
    /// Rows per index page, unless a resource sets its own.
    #[env("ADMIN_PER_PAGE", default = 25)]
    pub per_page: u64,
}

impl AdminConfig {
    /// Returns the path normalized to a leading slash and no trailing slash, such as `/admin`.
    #[must_use]
    pub fn normalized_path(&self) -> String {
        format!("/{}", self.path.trim().trim_matches('/'))
    }
}

/// Registers the panel's configuration, routes, views, and stylesheet.
///
/// Add it with `with_providers`, describing the [`Panel`] with the provider's methods.
#[derive(Debug, Clone, Default)]
pub struct AdminServiceProvider {
    panel: Panel,
}

impl AdminServiceProvider {
    /// A provider whose panel has no gate and no resources yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Lets into the panel only the users whom `ability` allows. See [`Panel::gate`].
    #[must_use]
    pub fn gate<U, A, Mk>(mut self, ability: A) -> Self
    where
        U: Authenticatable + Send + Sync + 'static,
        A: Ability<U, (), Mk> + 'static,
        Mk: 'static,
    {
        self.panel.gate(ability);
        self
    }

    /// Lets into the panel only the requests that `gate` allows. See [`Panel::gate_with`].
    #[must_use]
    pub fn gate_with<F>(mut self, gate: F) -> Self
    where
        F: for<'a> Fn(&'a Request) -> BoxFuture<'a, laravel::Result<()>> + Send + Sync + 'static,
    {
        self.panel.gate_with(gate);
        self
    }

    /// Adds a resource. The navigation lists resources in the order they are added.
    #[must_use]
    pub fn resource<M: Model>(mut self, resource: Resource<M>) -> Self {
        self.panel.resource(resource);
        self
    }
}

impl ServiceProvider for AdminServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(self.panel.clone());

        let path = app.config().section::<AdminConfig>().normalized_path();
        app.views().namespace(NAMESPACE, laravel::embed!("resources/views"));
        app.routing().assets(NAMESPACE, laravel::embed!("public"));
        app.routing().web(move |route| {
            route
                .prefix(&path)
                .middleware(laravel::auth::Authenticate)
                .middleware(require_access)
                .group(|route| {
                    route.get("/", dashboard);
                    route.get("/{resource}", index);
                    route.get("/{resource}/create", create);
                    route.post("/{resource}", store);
                    route.get("/{resource}/{id}/edit", edit);
                    route.put("/{resource}/{id}", update);
                    route.get("/{resource}/{id}/delete", confirm_delete);
                    route.delete("/{resource}/{id}", destroy);
                });
        });
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let config = app.config().section::<AdminConfig>();
        if config.normalized_path() == "/" {
            return Err(laravel::abort_with(
                500,
                "admin: the panel needs a path of its own, such as /admin: set ADMIN_PATH",
            ));
        }
        if config.per_page == 0 {
            return Err(laravel::abort_with(500, "admin: ADMIN_PER_PAGE must be at least 1"));
        }

        let panel = app.resolve::<Panel>().await?;
        panel
            .check()
            .map_err(|message| laravel::abort_with(500, format!("admin: {message}")))
    }
}
