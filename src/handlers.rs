//! The panel's route handlers and middleware. The routes are registered by
//! [`AdminServiceProvider`](crate::AdminServiceProvider); the handlers are public so applications
//! can link to them with `route!`.

use laravel::container::Inject;
use laravel::http::{IntoResponse, Next, Request, Response, middleware};
use laravel::view::view;

use crate::AdminConfig;
use crate::pages::{Card, DashboardPage, Layout, NavItem};
use crate::panel::Panel;
use crate::resource::DynResource;

/// The panel's settings for one request.
pub(crate) struct Site {
    pub(crate) base: String,
    pub(crate) title: String,
    pub(crate) per_page: u64,
}

impl Site {
    fn current() -> Self {
        let config = laravel::config();
        let admin = config.section::<AdminConfig>();
        Self {
            base: admin.normalized_path(),
            title: admin.title.clone(),
            per_page: admin.per_page,
        }
    }
}

/// Builds what the layout needs: the navigation lists the resources the user may view.
pub(crate) async fn layout(
    site: &Site,
    panel: &Panel,
    request: &Request,
    page_title: &str,
    active: &str,
) -> laravel::Result<Layout> {
    let mut navigation = Vec::new();
    for resource in &panel.resources {
        if resource.allowed(request, crate::Action::View).await? {
            let info = resource.info(&site.base);
            navigation.push(NavItem {
                active: info.slug == active,
                label: info.label,
                url: info.index_url,
            });
        }
    }

    Ok(Layout {
        title: site.title.clone(),
        page_title: page_title.to_owned(),
        home_url: site.base.clone(),
        navigation,
    })
}

/// Lets through only the requests that the panel's gate allows. Every panel route runs it after
/// `Authenticate`; you may put it on routes of your own that belong to the panel.
#[middleware]
pub async fn require_access(panel: Inject<Panel>, request: Request, next: Next) -> laravel::Result<Response> {
    match &panel.gate {
        Some(gate) => gate(&request).await?,
        None => return Err(laravel::abort(403)),
    }

    Ok(next.run(request).await)
}

fn resource<'a>(panel: &'a Panel, request: &Request) -> laravel::Result<&'a dyn DynResource> {
    let slug = request.route("resource").unwrap_or_default();
    panel
        .find(slug)
        .map(|found| &**found)
        .ok_or_else(|| laravel::abort(404))
}

fn id(request: &Request) -> String {
    request.route("id").unwrap_or_default().to_owned()
}

/// `GET /admin`: a card for each resource the user may view, with its number of records.
pub async fn dashboard(panel: Inject<Panel>, request: Request) -> laravel::Result<Response> {
    let site = Site::current();
    let mut cards = Vec::new();
    for resource in &panel.resources {
        if resource.allowed(&request, crate::Action::View).await? {
            let info = resource.info(&site.base);
            cards.push(Card {
                label: info.label,
                count: resource.count().await?,
                url: info.index_url,
            });
        }
    }
    let page = DashboardPage {
        layout: layout(&site, &panel, &request, "Dashboard", "").await?,
        cards,
    };

    Ok(view("admin::dashboard", page).into_response())
}

/// `GET /admin/{resource}`: the table of records, with search, filters, sorting, and pagination.
pub async fn index(panel: Inject<Panel>, request: Request) -> laravel::Result<Response> {
    let site = Site::current();
    resource(&panel, &request)?.index(&site, &panel, &request).await
}

/// `GET /admin/{resource}/create`: the create form.
pub async fn create(panel: Inject<Panel>, request: Request) -> laravel::Result<Response> {
    let site = Site::current();
    resource(&panel, &request)?.create(&site, &panel, &request).await
}

/// `POST /admin/{resource}`: validates the form and creates the record.
pub async fn store(panel: Inject<Panel>, request: Request) -> laravel::Result<Response> {
    let site = Site::current();
    resource(&panel, &request)?.store(&site, &request).await
}

/// `GET /admin/{resource}/{id}/edit`: the edit form.
pub async fn edit(panel: Inject<Panel>, request: Request) -> laravel::Result<Response> {
    let site = Site::current();
    let id = id(&request);
    resource(&panel, &request)?.edit(&site, &panel, &request, &id).await
}

/// `PUT /admin/{resource}/{id}`: validates the form and saves the record.
pub async fn update(panel: Inject<Panel>, request: Request) -> laravel::Result<Response> {
    let site = Site::current();
    let id = id(&request);
    resource(&panel, &request)?.update(&site, &request, &id).await
}

/// `GET /admin/{resource}/{id}/delete`: asks the user to confirm the delete, without JavaScript.
pub async fn confirm_delete(panel: Inject<Panel>, request: Request) -> laravel::Result<Response> {
    let site = Site::current();
    let id = id(&request);
    resource(&panel, &request)?
        .confirm_delete(&site, &panel, &request, &id)
        .await
}

/// `DELETE /admin/{resource}/{id}`: deletes the record.
pub async fn destroy(panel: Inject<Panel>, request: Request) -> laravel::Result<Response> {
    let site = Site::current();
    let id = id(&request);
    resource(&panel, &request)?.destroy(&site, &request, &id).await
}
