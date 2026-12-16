mod common;

use common::{Post, User, post, user};
use laravel::OrAbort;
use laravel::hash;
use laravel::testing::prelude::*;

fn post_path(post: &Post, suffix: &str) -> String {
    format!("/admin/posts/{}{suffix}", post.id)
}

#[laravel::test(app = common::create)]
async fn the_dashboard_counts_each_resource(app: Application) -> laravel::Result<()> {
    let taylor = user("taylor", true).await?;
    post(&taylor, "Hello", "draft").await?;
    post(&taylor, "World", "published").await?;

    app.get("/admin")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_see_in_order(&["Posts", "2", "Users", "1"]);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn guests_and_users_the_gate_denies_cant_enter(app: Application) -> laravel::Result<()> {
    let jess = user("jess", false).await?;
    let draft = post(&jess, "Hello", "draft").await?;

    // The test app has no login page, so Authenticate answers a guest with a 401.
    app.get("/admin").await.assert_unauthorized();
    app.get("/admin").acting_as(&jess).await.assert_forbidden();
    app.get("/admin/posts").acting_as(&jess).await.assert_forbidden();
    app.delete(&post_path(&draft, ""))
        .acting_as(&jess)
        .await
        .assert_forbidden();
    assert!(Post::query().filter(Post::id.eq(draft.id)).first().await?.is_some());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_index_sorts_searches_and_paginates(app: Application) -> laravel::Result<()> {
    let taylor = user("taylor", true).await?;
    post(&taylor, "Beta", "draft").await?;
    post(&taylor, "Alpha", "published").await?;
    post(&taylor, "Gamma", "draft").await?;

    // The posts resource sorts by title and shows two rows per page.
    app.get("/admin/posts")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_see_in_order(&["Alpha", "taylor", "Published", "Beta"])
        .assert_dont_see("Gamma")
        .assert_see("Showing 1 to 2 of 3");

    app.get("/admin/posts?page=2")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_see("Gamma")
        .assert_dont_see("Alpha");

    app.get("/admin/posts?sort=title&direction=desc")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_see_in_order(&["Gamma", "Beta"]);

    app.get("/admin/posts?search=alp")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_see("Alpha")
        .assert_dont_see("Beta");

    // A column that isn't sortable falls back to the default sort.
    app.get("/admin/posts?sort=body&direction=desc")
        .acting_as(&taylor)
        .await
        .assert_see_in_order(&["Alpha", "Beta"]);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_index_filters(app: Application) -> laravel::Result<()> {
    let taylor = user("taylor", true).await?;
    post(&taylor, "Draft one", "draft").await?;
    post(&taylor, "Live one", "published").await?;

    app.get("/admin/posts?filter%5Bstatus%5D=published")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_see("Live one")
        .assert_dont_see("Draft one");

    app.get("/admin/posts?filter%5Bpublished%5D=0")
        .acting_as(&taylor)
        .await
        .assert_see("of 2");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn creating_fails_validation_and_keeps_the_input(app: Application) -> laravel::Result<()> {
    let taylor = user("taylor", true).await?;

    app.get("/admin/posts/create")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_see_html(r#"name="title""#)
        .assert_see("taylor");

    app.post("/admin/posts")
        .acting_as(&taylor)
        .from("/admin/posts/create")
        .form([
            ("user_id", "999"),
            ("title", ""),
            ("body", "Some text"),
            ("status", "archived"),
        ])
        .await
        .assert_redirect_back_with_errors(&["user_id", "title", "status"])
        .assert_session_has_input("body", "Some text");

    assert_eq!(Post::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn creating_stores_the_record(app: Application) -> laravel::Result<()> {
    let taylor = user("taylor", true).await?;
    let author = taylor.id.to_string();

    app.post("/admin/posts")
        .acting_as(&taylor)
        .from("/admin/posts/create")
        .form([
            ("user_id", author.as_str()),
            ("title", "Hello"),
            ("body", "First post"),
            ("status", "draft"),
            ("published", "1"),
            ("views", "7"),
        ])
        .await
        .assert_redirect_to("/admin/posts");

    let post = Post::query()
        .filter(Post::title.eq("Hello"))
        .first()
        .await?
        .or_abort(404)?;
    assert_eq!(post.user_id, taylor.id);
    assert_eq!(post.body.as_deref(), Some("First post"));
    assert!(post.published);
    assert_eq!(post.views, 7);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn passwords_are_hashed_and_kept_when_left_blank(app: Application) -> laravel::Result<()> {
    let taylor = user("taylor", true).await?;

    app.post("/admin/users")
        .acting_as(&taylor)
        .from("/admin/users/create")
        .form([("name", "Abigail"), ("email", "abigail@example.com")])
        .await
        .assert_redirect_back_with_errors(&["password"]);

    app.post("/admin/users")
        .acting_as(&taylor)
        .from("/admin/users/create")
        .form([
            ("name", "Abigail"),
            ("email", "abigail@example.com"),
            ("password", "secret-password"),
            ("is_admin", "0"),
        ])
        .await
        .assert_redirect_to("/admin/users");

    let abigail = User::query()
        .filter(User::email.eq("abigail@example.com"))
        .first()
        .await?
        .or_abort(404)?;
    assert!(hash::check("secret-password", &abigail.password).await);

    let path = format!("/admin/users/{}", abigail.id);
    app.put(&path)
        .acting_as(&taylor)
        .from(&format!("{path}/edit"))
        .form([
            ("name", "Abigail Otwell"),
            ("email", "abigail@example.com"),
            ("password", ""),
            ("is_admin", "1"),
        ])
        .await
        .assert_redirect_to("/admin/users");

    let updated = User::query()
        .filter(User::id.eq(abigail.id))
        .first()
        .await?
        .or_abort(404)?;
    assert_eq!(updated.name, "Abigail Otwell");
    assert!(updated.is_admin);
    assert!(hash::check("secret-password", &updated.password).await);

    // Another user's email is taken.
    app.put(&path)
        .acting_as(&taylor)
        .from(&format!("{path}/edit"))
        .form([("name", "Abigail"), ("email", "taylor@example.com"), ("is_admin", "0")])
        .await
        .assert_redirect_back_with_errors(&["email"]);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn editing_updates_the_record(app: Application) -> laravel::Result<()> {
    let taylor = user("taylor", true).await?;
    let hello = post(&taylor, "Hello", "draft").await?;
    let author = taylor.id.to_string();

    app.get(&post_path(&hello, "/edit"))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_see_html(r#"value="Hello""#)
        .assert_see_html(r#"name="_method" value="PUT""#);

    app.put(&post_path(&hello, ""))
        .acting_as(&taylor)
        .from(&post_path(&hello, "/edit"))
        .form([
            ("user_id", author.as_str()),
            ("title", ""),
            ("status", "draft"),
            ("published", "0"),
        ])
        .await
        .assert_redirect_back_with_errors(&["title"]);

    app.put(&post_path(&hello, ""))
        .acting_as(&taylor)
        .from(&post_path(&hello, "/edit"))
        .form([
            ("user_id", author.as_str()),
            ("title", "Hello again"),
            ("status", "published"),
            ("published", "1"),
            ("views", "3"),
        ])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_see("Post updated.");

    let updated = Post::query()
        .filter(Post::id.eq(hello.id))
        .first()
        .await?
        .or_abort(404)?;
    assert_eq!(updated.title, "Hello again");
    assert_eq!(updated.status, "published");
    assert!(updated.published);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn deleting_asks_first_and_respects_the_policy(app: Application) -> laravel::Result<()> {
    let taylor = user("taylor", true).await?;
    let draft = post(&taylor, "Draft", "draft").await?;
    let live = post(&taylor, "Live", "published").await?;

    app.get(&post_path(&draft, "/delete"))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_see("Are you sure you want to delete")
        .assert_see_html(r#"name="_method" value="DELETE""#);

    app.delete(&post_path(&draft, ""))
        .acting_as(&taylor)
        .await
        .assert_redirect_to("/admin/posts");
    assert!(Post::query().filter(Post::id.eq(draft.id)).first().await?.is_none());

    app.get(&post_path(&live, "/delete"))
        .acting_as(&taylor)
        .await
        .assert_forbidden();
    app.delete(&post_path(&live, ""))
        .acting_as(&taylor)
        .await
        .assert_forbidden();
    assert!(Post::query().filter(Post::id.eq(live.id)).first().await?.is_some());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn unknown_resources_and_records_are_not_found(app: Application) -> laravel::Result<()> {
    let taylor = user("taylor", true).await?;

    app.get("/admin/widgets").acting_as(&taylor).await.assert_not_found();
    app.get("/admin/posts/999999/edit")
        .acting_as(&taylor)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_stylesheet_is_served(app: Application) {
    app.get("/vendor/admin/admin.css")
        .await
        .assert_ok()
        .assert_see("prefers-color-scheme");
}

#[laravel::test(app = backstage)]
async fn the_path_comes_from_the_environment(app: Application) {
    app.get("/backstage/posts").await.assert_unauthorized();
    app.get("/admin/posts").await.assert_not_found();
}

fn backstage() -> Application {
    common::configure().with_env("ADMIN_PATH", "backstage").create()
}

#[laravel::test]
async fn a_panel_without_a_gate_stops_the_application() {
    let result = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(crenspire_admin::AdminServiceProvider::new());
        })
        .create()
        .boot()
        .await;

    let error = result.err().map(|error| error.to_string()).unwrap_or_default();
    assert!(error.contains("gate"), "got {error:?}");
}
