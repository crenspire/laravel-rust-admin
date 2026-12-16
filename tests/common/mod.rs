#![allow(dead_code)]

use crenspire_admin::{Action, AdminServiceProvider, Choice, Column, Field, Filter, Resource};
use laravel::auth::{Authenticatable, RememberToken, policy};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::model::{self, model};
use laravel::time::Timestamp;
use laravel::validation::Rule;
use laravel::{Application, model::create};

laravel::db::migrations!(fn migrations = "tests/migrations");

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[default]
    pub is_admin: bool,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct Post {
    pub id: i64,
    pub user_id: i64,
    pub title: String,
    pub body: Option<String>,
    pub status: String,
    #[default]
    pub published: bool,
    #[default]
    pub views: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct AdminPolicy;

#[policy]
impl AdminPolicy {
    pub fn access(user: &User) -> bool {
        user.is_admin
    }
}

pub struct PostPolicy;

#[policy]
impl PostPolicy {
    /// Published posts can't be deleted.
    pub fn delete(_user: &User, post: &Post) -> bool {
        post.status != "published"
    }
}

pub fn posts() -> Resource<Post> {
    let statuses = Choice::list(&["draft", "published"]);

    Resource::<Post>::new()
        .per_page(2)
        .column(Column::new(Post::title).sortable().searchable())
        .column(Column::new(Post::user_id).label("Author"))
        .column(Column::new(Post::status).sortable())
        .column(Column::new(Post::published))
        .field(
            Field::belongs_to(Post::user_id, User::id, User::name)
                .label("Author")
                .required(),
        )
        .field(Field::text(Post::title).required().rules([Rule::max_length(255)]))
        .field(Field::textarea(Post::body))
        .field(Field::select(Post::status, statuses.clone()).required())
        .field(Field::boolean(Post::published))
        .field(Field::number(Post::views))
        .filter(Filter::select(Post::status, statuses))
        .filter(Filter::boolean(Post::published))
        .sort_by(Post::title)
        .can(|request, action, post| {
            Box::pin(async move {
                match (action, post) {
                    (Action::Delete, Some(post)) => request.can(PostPolicy::delete, post).await,
                    _ => Ok(true),
                }
            })
        })
}

pub fn users() -> Resource<User> {
    Resource::<User>::new()
        .column(Column::new(User::name).sortable().searchable())
        .column(Column::new(User::email).sortable().searchable())
        .field(Field::text(User::name).required())
        .field(Field::email(User::email).required().unique())
        .field(Field::password(User::password).creation_rules([Rule::required(), Rule::min_length(8)]))
        .field(Field::boolean(User::is_admin).label("Administrator"))
}

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("DATABASE_URL", "sqlite::memory:"), ("BCRYPT_ROUNDS", "4")])
        .with_migrations(migrations())
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_providers(|providers| {
            providers.add(
                AdminServiceProvider::new()
                    .gate(AdminPolicy::access)
                    .resource(posts())
                    .resource(users()),
            );
        })
        .refresh_database()
}

pub fn create() -> Application {
    configure().create()
}

pub async fn user(name: &str, is_admin: bool) -> laravel::Result<User> {
    create!(User {
        name,
        email: format!("{name}@example.com"),
        password: "password",
        is_admin,
    })
    .await
}

pub async fn post(author: &User, title: &str, status: &str) -> laravel::Result<Post> {
    create!(Post {
        user_id: author.id,
        title,
        status,
    })
    .await
}
