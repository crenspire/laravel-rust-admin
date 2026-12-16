use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use laravel::auth::{Ability, Authenticatable};
use laravel::http::Request;
use laravel::model::Model;

use crate::resource::{DynResource, Resource};

/// A boxed, sendable future, the return type of gates and `can` callbacks.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The gate: allows (`Ok(())`) or denies (an error, usually a `403`) the request's user.
pub(crate) type Gate = Arc<dyn for<'a> Fn(&'a Request) -> BoxFuture<'a, laravel::Result<()>> + Send + Sync>;

/// What a user does with a resource, for [`Resource::can`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Lists the records: the dashboard card, the navigation link, and the index page. There is no
    /// record.
    View,
    /// Shows the create form and stores a new record. There is no record.
    Create,
    /// Shows the edit form and saves a record.
    Update,
    /// Deletes a record.
    Delete,
}

/// The admin panel: who may use it, and the resources it manages.
///
/// Describe it on the [`AdminServiceProvider`](crate::AdminServiceProvider).
#[derive(Default, Clone)]
pub struct Panel {
    pub(crate) gate: Option<Gate>,
    pub(crate) resources: Vec<Arc<dyn DynResource>>,
}

impl fmt::Debug for Panel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Panel")
            .field("gate", &self.gate.is_some())
            .field(
                "resources",
                &self.resources.iter().map(|r| r.slug().to_owned()).collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl Panel {
    /// Lets into the panel only the users whom `ability`, a policy method that takes no record,
    /// allows, checked with `request.authorize`:
    ///
    /// ```ignore
    /// AdminServiceProvider::new().gate(AdminPolicy::access);
    /// ```
    pub fn gate<U, A, Mk>(&mut self, ability: A) -> &mut Self
    where
        U: Authenticatable + Send + Sync + 'static,
        A: Ability<U, (), Mk> + 'static,
        Mk: 'static,
    {
        self.gate = Some(Arc::new(gate_fn(move |request| {
            Box::pin(async move { request.authorize::<U, (), Mk>(ability, ()).await })
        })));
        self
    }

    /// Lets into the panel only the requests that `gate` allows. Return an error, such as
    /// `laravel::abort(403)`, to deny.
    pub fn gate_with<F>(&mut self, gate: F) -> &mut Self
    where
        F: for<'a> Fn(&'a Request) -> BoxFuture<'a, laravel::Result<()>> + Send + Sync + 'static,
    {
        self.gate = Some(Arc::new(gate));
        self
    }

    /// Adds a resource. The navigation lists resources in the order they are added.
    pub fn resource<M: Model>(&mut self, resource: Resource<M>) -> &mut Self {
        self.resources.push(Arc::new(resource));
        self
    }

    /// Returns the slugs of the resources, in navigation order.
    #[must_use]
    pub fn slugs(&self) -> Vec<String> {
        self.resources.iter().map(|r| r.slug().to_owned()).collect()
    }

    pub(crate) fn find(&self, slug: &str) -> Option<&Arc<dyn DynResource>> {
        self.resources.iter().find(|r| r.slug() == slug)
    }

    /// Checks the panel at boot: a gate is required, slugs must be unique, and every column must
    /// belong to its model.
    pub(crate) fn check(&self) -> Result<(), String> {
        if self.gate.is_none() {
            return Err("call `AdminServiceProvider::gate(..)` to decide who may use the panel".into());
        }
        let mut slugs = Vec::new();
        for resource in &self.resources {
            resource.check()?;
            let slug = resource.slug().to_owned();
            if slugs.contains(&slug) {
                return Err(format!(
                    "two resources use the slug `{slug}`: give one a slug of its own"
                ));
            }
            slugs.push(slug);
        }
        Ok(())
    }
}

/// Pins a closure to the higher-ranked signature of a gate, so the compiler infers that its future
/// borrows the request.
fn gate_fn<F>(gate: F) -> F
where
    F: for<'a> Fn(&'a Request) -> BoxFuture<'a, laravel::Result<()>>,
{
    gate
}
