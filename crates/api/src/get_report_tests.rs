//! Access control tests for the single report endpoints (`GET /post/report`,
//! `GET /comment/report`, `GET /private_message/report`).
//!
//! Like the list endpoints, only admins and moderators may call them: admins see every report,
//! moderators only the reports of communities they moderate, and nobody sees reports of a
//! community they are banned from. Private message reports are admin only. A report the caller
//! may not see must look exactly like a report that does not exist.

use crate::{
  comment_report::get::get_comment_report,
  post_report::get::get_post_report,
  private_message_report::get::get_pm_report,
};
use activitypub_federation::config::{Data, FederationMiddleware};
use actix_web::{
  body::to_bytes,
  http::StatusCode,
  test::{call_service, init_service, TestRequest},
  web::{self, Bytes, Query},
  App,
  ResponseError,
};
use lemmy_api_common::{
  comment::GetCommentReport,
  context::LemmyContext,
  post::GetPostReport,
  private_message::GetPrivateMessageReport,
};
use lemmy_db_schema::{
  newtypes::{CommentReportId, PostReportId, PrivateMessageReportId},
  source::{
    comment::{Comment, CommentInsertForm, CommentUpdateForm},
    comment_report::{CommentReport, CommentReportForm},
    community::{
      Community,
      CommunityInsertForm,
      CommunityModerator,
      CommunityModeratorForm,
      CommunityPersonBan,
      CommunityPersonBanForm,
    },
    instance::Instance,
    local_user::{LocalUser, LocalUserInsertForm},
    person::{Person, PersonInsertForm, PersonUpdateForm},
    post::{Post, PostHide, PostInsertForm, PostUpdateForm},
    post_report::{PostReport, PostReportForm},
    private_message::{PrivateMessage, PrivateMessageInsertForm},
    private_message_report::{PrivateMessageReport, PrivateMessageReportForm},
  },
  traits::{Bannable, Crud, Joinable, Reportable},
  utils::DbPool,
};
use lemmy_db_views::{
  comment_report_view::CommentReportQuery,
  post_report_view::PostReportQuery,
  structs::{CommentReportView, LocalUserView, PostReportView},
};
use lemmy_utils::error::{LemmyErrorType, LemmyResult};
use pretty_assertions::assert_eq;
use serial_test::serial;
use std::collections::HashSet;

struct Fixture {
  instance: Instance,
  admin: LocalUserView,
  /// Moderator of community A
  mod_a: LocalUserView,
  /// Moderator of community B
  mod_b: LocalUserView,
  /// Plain user without any moderator role, creator of the reported content
  user: LocalUserView,
  /// Plain user who created all reports
  reporter: LocalUserView,
  community_a: Community,
  community_b: Community,
  post_a: Post,
  comment_a: Comment,
  post_report_a: PostReport,
  post_report_b: PostReport,
  comment_report_a: CommentReport,
  pm_report: PrivateMessageReport,
}

async fn create_user(
  pool: &mut DbPool<'_>,
  instance: &Instance,
  name: &str,
  admin: bool,
) -> LemmyResult<LocalUserView> {
  let person = Person::create(pool, &PersonInsertForm::test_form(instance.id, name)).await?;
  let form = if admin {
    LocalUserInsertForm::test_form_admin(person.id)
  } else {
    LocalUserInsertForm::test_form(person.id)
  };
  LocalUser::create(pool, &form, vec![]).await?;
  LocalUserView::read_person(pool, person.id)
    .await?
    .ok_or(LemmyErrorType::CouldntFindPerson.into())
}

async fn create_community(
  pool: &mut DbPool<'_>,
  instance: &Instance,
  name: &str,
  moderator: &LocalUserView,
) -> LemmyResult<Community> {
  let form = CommunityInsertForm::builder()
    .name(name.to_string())
    .title(name.to_string())
    .public_key("pubkey".to_string())
    .instance_id(instance.id)
    .build();
  let community = Community::create(pool, &form).await?;
  CommunityModerator::join(
    pool,
    &CommunityModeratorForm {
      community_id: community.id,
      person_id: moderator.person.id,
    },
  )
  .await?;
  Ok(community)
}

async fn create_post_with_report(
  pool: &mut DbPool<'_>,
  community: &Community,
  creator: &Person,
  reporter: &Person,
) -> LemmyResult<(Post, PostReport)> {
  let form = PostInsertForm::builder()
    .name("reported post".into())
    .creator_id(creator.id)
    .community_id(community.id)
    .build();
  let post = Post::create(pool, &form).await?;
  let report = PostReport::report(
    pool,
    &PostReportForm {
      creator_id: reporter.id,
      post_id: post.id,
      original_post_name: post.name.clone(),
      original_post_url: None,
      original_post_body: None,
      reason: "spam".into(),
    },
  )
  .await?;
  Ok((post, report))
}

async fn setup(pool: &mut DbPool<'_>) -> LemmyResult<Fixture> {
  let instance = Instance::read_or_create(pool, "report-get.tld".to_string()).await?;

  let admin = create_user(pool, &instance, "rg_admin", true).await?;
  let mod_a = create_user(pool, &instance, "rg_mod_a", false).await?;
  let mod_b = create_user(pool, &instance, "rg_mod_b", false).await?;
  let user = create_user(pool, &instance, "rg_user", false).await?;
  let reporter = create_user(pool, &instance, "rg_reporter", false).await?;

  let community_a = create_community(pool, &instance, "rg_community_a", &mod_a).await?;
  let community_b = create_community(pool, &instance, "rg_community_b", &mod_b).await?;

  let (post_a, post_report_a) =
    create_post_with_report(pool, &community_a, &user.person, &reporter.person).await?;
  let (_, post_report_b) =
    create_post_with_report(pool, &community_b, &user.person, &reporter.person).await?;

  let comment_form = CommentInsertForm::builder()
    .content("reported comment".into())
    .creator_id(user.person.id)
    .post_id(post_a.id)
    .build();
  let comment_a = Comment::create(pool, &comment_form, None).await?;
  let comment_report_a = CommentReport::report(
    pool,
    &CommentReportForm {
      creator_id: reporter.person.id,
      comment_id: comment_a.id,
      original_comment_text: comment_a.content.clone(),
      reason: "rude".into(),
    },
  )
  .await?;

  let pm_form = PrivateMessageInsertForm::builder()
    .creator_id(user.person.id)
    .recipient_id(reporter.person.id)
    .content("reported message".to_string())
    .build();
  let pm = PrivateMessage::create(pool, &pm_form).await?;
  let pm_report = PrivateMessageReport::report(
    pool,
    &PrivateMessageReportForm {
      creator_id: reporter.person.id,
      original_pm_text: pm.content.clone(),
      private_message_id: pm.id,
      reason: "harassment".to_string(),
    },
  )
  .await?;

  Ok(Fixture {
    instance,
    admin,
    mod_a,
    mod_b,
    user,
    reporter,
    community_a,
    community_b,
    post_a,
    comment_a,
    post_report_a,
    post_report_b,
    comment_report_a,
    pm_report,
  })
}

async fn get_post(
  context: &Data<LemmyContext>,
  user: &LocalUserView,
  report_id: PostReportId,
) -> LemmyResult<PostReportId> {
  let res = get_post_report(
    Query(GetPostReport { report_id }),
    context.reset_request_count(),
    user.clone(),
  )
  .await?;
  Ok(res.post_report_view.post_report.id)
}

async fn get_comment(
  context: &Data<LemmyContext>,
  user: &LocalUserView,
  report_id: CommentReportId,
) -> LemmyResult<CommentReportId> {
  let res = get_comment_report(
    Query(GetCommentReport { report_id }),
    context.reset_request_count(),
    user.clone(),
  )
  .await?;
  Ok(res.comment_report_view.comment_report.id)
}

async fn get_pm(
  context: &Data<LemmyContext>,
  user: &LocalUserView,
  report_id: PrivateMessageReportId,
) -> LemmyResult<PrivateMessageReportId> {
  let res = get_pm_report(
    Query(GetPrivateMessageReport { report_id }),
    context.reset_request_count(),
    user.clone(),
  )
  .await?;
  Ok(res.private_message_report_view.private_message_report.id)
}

fn error_of<T>(res: LemmyResult<T>) -> Option<LemmyErrorType> {
  res.err().map(|e| e.error_type)
}

/// The HTTP status and body a client would receive for this error.
async fn http_error<T>(res: LemmyResult<T>) -> Option<(StatusCode, Bytes)> {
  let response = res.err()?.error_response();
  let status = response.status();
  let body = to_bytes(response.into_body()).await.ok()?;
  Some((status, body))
}

/// Reloads the user so changes to the person (ban, deletion) are visible, as on a new request.
async fn reload(pool: &mut DbPool<'_>, user: &LocalUserView) -> LemmyResult<LocalUserView> {
  LocalUserView::read_person(pool, user.person.id)
    .await?
    .ok_or(LemmyErrorType::CouldntFindPerson.into())
}

/// True if the list endpoint query shows this post report to the user.
async fn post_report_listed(
  pool: &mut DbPool<'_>,
  user: &LocalUserView,
  report_id: PostReportId,
) -> LemmyResult<bool> {
  let reports = PostReportQuery::default().list(pool, user).await?;
  Ok(reports.iter().any(|r| r.post_report.id == report_id))
}

/// True if the list endpoint query shows this comment report to the user.
async fn comment_report_listed(
  pool: &mut DbPool<'_>,
  user: &LocalUserView,
  report_id: CommentReportId,
) -> LemmyResult<bool> {
  let reports = CommentReportQuery::default().list(pool, user).await?;
  Ok(reports.iter().any(|r| r.comment_report.id == report_id))
}

/// Unresolved post and comment reports of the community, as counted for the report badge
async fn report_counts(
  pool: &mut DbPool<'_>,
  user: &LocalUserView,
  community: &Community,
) -> LemmyResult<i64> {
  let admin = user.local_user.admin;
  let id = Some(community.id);
  Ok(
    PostReportView::get_report_count(pool, user.person.id, admin, id).await?
      + CommentReportView::get_report_count(pool, user.person.id, admin, id).await?,
  )
}

#[tokio::test]
#[serial]
async fn test_get_single_report_access() -> LemmyResult<()> {
  let context = LemmyContext::init_test_context().await;
  let pool = &mut context.pool();
  let f = setup(pool).await?;

  let missing_post_report = PostReportId(f.post_report_b.id.0 + 1000);
  let missing_comment_report = CommentReportId(f.comment_report_a.id.0 + 1000);
  let missing_pm_report = PrivateMessageReportId(f.pm_report.id.0 + 1000);

  // Moderator of the report's community and admin can read it
  assert_eq!(
    f.post_report_a.id,
    get_post(&context, &f.mod_a, f.post_report_a.id).await?
  );
  assert_eq!(
    f.post_report_a.id,
    get_post(&context, &f.admin, f.post_report_a.id).await?
  );
  assert_eq!(
    f.post_report_b.id,
    get_post(&context, &f.admin, f.post_report_b.id).await?
  );
  assert_eq!(
    f.comment_report_a.id,
    get_comment(&context, &f.mod_a, f.comment_report_a.id).await?
  );
  assert_eq!(
    f.comment_report_a.id,
    get_comment(&context, &f.admin, f.comment_report_a.id).await?
  );

  // Moderator of another community gets the same answer as for a missing report
  let not_found = Some(LemmyErrorType::CouldntFindPostReport);
  assert_eq!(
    not_found,
    error_of(get_post(&context, &f.mod_b, f.post_report_a.id).await)
  );
  assert_eq!(
    not_found,
    error_of(get_post(&context, &f.mod_b, missing_post_report).await)
  );
  assert_eq!(
    not_found,
    error_of(get_post(&context, &f.mod_a, f.post_report_b.id).await)
  );
  assert_eq!(
    not_found,
    error_of(get_post(&context, &f.mod_a, missing_post_report).await)
  );
  assert_eq!(
    not_found,
    error_of(get_post(&context, &f.admin, missing_post_report).await)
  );
  let not_found = Some(LemmyErrorType::CouldntFindCommentReport);
  assert_eq!(
    not_found,
    error_of(get_comment(&context, &f.mod_b, f.comment_report_a.id).await)
  );
  assert_eq!(
    not_found,
    error_of(get_comment(&context, &f.mod_b, missing_comment_report).await)
  );
  assert_eq!(
    not_found,
    error_of(get_comment(&context, &f.admin, missing_comment_report).await)
  );

  // A plain user is rejected the same way for existing and missing ids
  let not_mod = Some(LemmyErrorType::NotAModOrAdmin);
  assert_eq!(
    not_mod,
    error_of(get_post(&context, &f.user, f.post_report_a.id).await)
  );
  assert_eq!(
    not_mod,
    error_of(get_post(&context, &f.user, missing_post_report).await)
  );
  assert_eq!(
    not_mod,
    error_of(get_comment(&context, &f.user, f.comment_report_a.id).await)
  );
  assert_eq!(
    not_mod,
    error_of(get_comment(&context, &f.user, missing_comment_report).await)
  );

  // Neither the reporter nor the reported user can read the report, not even their own
  for user in [&f.reporter, &f.user] {
    assert_eq!(
      not_mod,
      error_of(get_post(&context, user, f.post_report_a.id).await)
    );
    assert_eq!(
      not_mod,
      error_of(get_comment(&context, user, f.comment_report_a.id).await)
    );
    assert_eq!(
      Some(LemmyErrorType::NotAnAdmin),
      error_of(get_pm(&context, user, f.pm_report.id).await)
    );
  }

  // A moderator of another community gets byte for byte the same HTTP response for a report
  // of community A as for an id that doesn't exist
  let foreign = http_error(get_post(&context, &f.mod_b, f.post_report_a.id).await).await;
  let missing = http_error(get_post(&context, &f.mod_b, missing_post_report).await).await;
  assert!(foreign.is_some());
  assert_eq!(foreign, missing);
  let foreign = http_error(get_comment(&context, &f.mod_b, f.comment_report_a.id).await).await;
  let missing = http_error(get_comment(&context, &f.mod_b, missing_comment_report).await).await;
  assert!(foreign.is_some());
  assert_eq!(foreign, missing);

  // Visibility matches the list endpoints
  for (user, expected) in [(&f.admin, true), (&f.mod_a, true), (&f.mod_b, false)] {
    assert_eq!(
      expected,
      post_report_listed(pool, user, f.post_report_a.id).await?
    );
    assert_eq!(
      expected,
      get_post(&context, user, f.post_report_a.id).await.is_ok()
    );
    assert_eq!(
      expected,
      comment_report_listed(pool, user, f.comment_report_a.id).await?
    );
    assert_eq!(
      expected,
      get_comment(&context, user, f.comment_report_a.id)
        .await
        .is_ok()
    );
  }

  // Private message reports are admin only, like the list endpoint
  assert_eq!(
    f.pm_report.id,
    get_pm(&context, &f.admin, f.pm_report.id).await?
  );
  let not_admin = Some(LemmyErrorType::NotAnAdmin);
  for user in [&f.mod_a, &f.mod_b, &f.user] {
    assert_eq!(
      not_admin,
      error_of(get_pm(&context, user, f.pm_report.id).await)
    );
    assert_eq!(
      not_admin,
      error_of(get_pm(&context, user, missing_pm_report).await)
    );
  }
  assert_eq!(
    Some(LemmyErrorType::CouldntFindPrivateMessageReport),
    error_of(get_pm(&context, &f.admin, missing_pm_report).await)
  );

  Instance::delete(pool, f.instance.id).await?;
  Ok(())
}

#[tokio::test]
#[serial]
async fn test_get_single_report_removed_content_and_mod_change() -> LemmyResult<()> {
  let context = LemmyContext::init_test_context().await;
  let pool = &mut context.pool();
  let f = setup(pool).await?;

  // Remove and delete the reported post and comment, and hide the post for the moderator.
  // Reports on such content stay readable for the moderator, as they do in the list.
  Post::update(
    pool,
    f.post_a.id,
    &PostUpdateForm {
      removed: Some(true),
      deleted: Some(true),
      ..Default::default()
    },
  )
  .await?;
  Comment::update(
    pool,
    f.comment_a.id,
    &CommentUpdateForm {
      removed: Some(true),
      deleted: Some(true),
      ..Default::default()
    },
  )
  .await?;
  PostHide::hide(pool, HashSet::from([f.post_a.id]), f.mod_a.person.id).await?;

  let post_report = get_post_report(
    Query(GetPostReport {
      report_id: f.post_report_a.id,
    }),
    context.reset_request_count(),
    f.mod_a.clone(),
  )
  .await?;
  assert!(post_report.post_report_view.post.removed);
  assert!(post_report.post_report_view.post.deleted);
  assert!(post_report.post_report_view.hidden);
  assert!(post_report_listed(pool, &f.mod_a, f.post_report_a.id).await?);

  let comment_report = get_comment_report(
    Query(GetCommentReport {
      report_id: f.comment_report_a.id,
    }),
    context.reset_request_count(),
    f.mod_a.clone(),
  )
  .await?;
  assert!(comment_report.comment_report_view.comment.removed);
  assert!(comment_report.comment_report_view.comment.deleted);
  assert!(comment_report_listed(pool, &f.mod_a, f.comment_report_a.id).await?);

  // Removed content does not open it up for other moderators or users
  assert_eq!(
    Some(LemmyErrorType::CouldntFindPostReport),
    error_of(get_post(&context, &f.mod_b, f.post_report_a.id).await)
  );
  assert_eq!(
    Some(LemmyErrorType::NotAModOrAdmin),
    error_of(get_comment(&context, &f.user, f.comment_report_a.id).await)
  );

  // Once mod_a is no longer moderator of community A (and of nothing else), access is gone
  CommunityModerator::leave(
    pool,
    &CommunityModeratorForm {
      community_id: f.community_a.id,
      person_id: f.mod_a.person.id,
    },
  )
  .await?;
  assert_eq!(
    Some(LemmyErrorType::NotAModOrAdmin),
    error_of(get_post(&context, &f.mod_a, f.post_report_a.id).await)
  );
  assert_eq!(
    Some(LemmyErrorType::NotAModOrAdmin),
    error_of(get_comment(&context, &f.mod_a, f.comment_report_a.id).await)
  );

  // A moderator who still moderates another community can't read reports of community A
  CommunityModerator::join(
    pool,
    &CommunityModeratorForm {
      community_id: f.community_b.id,
      person_id: f.mod_a.person.id,
    },
  )
  .await?;
  assert_eq!(
    Some(LemmyErrorType::CouldntFindPostReport),
    error_of(get_post(&context, &f.mod_a, f.post_report_a.id).await)
  );
  assert_eq!(
    Some(LemmyErrorType::CouldntFindCommentReport),
    error_of(get_comment(&context, &f.mod_a, f.comment_report_a.id).await)
  );
  assert!(!post_report_listed(pool, &f.mod_a, f.post_report_a.id).await?);
  assert_eq!(
    f.post_report_b.id,
    get_post(&context, &f.mod_a, f.post_report_b.id).await?
  );

  Instance::delete(pool, f.instance.id).await?;
  Ok(())
}

#[tokio::test]
#[serial]
async fn test_get_single_report_banned_and_deleted_users() -> LemmyResult<()> {
  let context = LemmyContext::init_test_context().await;
  let pool = &mut context.pool();
  let f = setup(pool).await?;
  let missing_post_report = PostReportId(f.post_report_b.id.0 + 1000);
  let missing_comment_report = CommentReportId(f.comment_report_a.id.0 + 1000);

  // A moderator banned from their own community loses access. Lemmy keeps the moderator role
  // on a community ban, so the shared report query filters it out; the answer is the same as
  // for a missing report, and the list hides the report as well.
  CommunityPersonBan::ban(
    pool,
    &CommunityPersonBanForm {
      community_id: f.community_a.id,
      person_id: f.mod_a.person.id,
      expires: None,
    },
  )
  .await?;
  let mod_a = reload(pool, &f.mod_a).await?;
  assert_eq!(
    http_error(get_post(&context, &mod_a, missing_post_report).await).await,
    http_error(get_post(&context, &mod_a, f.post_report_a.id).await).await
  );
  assert_eq!(
    Some(LemmyErrorType::CouldntFindPostReport),
    error_of(get_post(&context, &mod_a, f.post_report_a.id).await)
  );
  assert_eq!(
    Some(LemmyErrorType::CouldntFindCommentReport),
    error_of(get_comment(&context, &mod_a, f.comment_report_a.id).await)
  );
  assert!(!post_report_listed(pool, &mod_a, f.post_report_a.id).await?);
  assert!(!comment_report_listed(pool, &mod_a, f.comment_report_a.id).await?);
  assert_eq!(0, report_counts(pool, &mod_a, &f.community_a).await?);
  // Unbanning restores access
  CommunityPersonBan::unban(
    pool,
    &CommunityPersonBanForm {
      community_id: f.community_a.id,
      person_id: f.mod_a.person.id,
      expires: None,
    },
  )
  .await?;
  assert_eq!(
    f.post_report_a.id,
    get_post(&context, &mod_a, f.post_report_a.id).await?
  );
  assert!(post_report_listed(pool, &mod_a, f.post_report_a.id).await?);
  assert_eq!(2, report_counts(pool, &mod_a, &f.community_a).await?);

  // A community ban hides the reports from admins as well
  CommunityPersonBan::ban(
    pool,
    &CommunityPersonBanForm {
      community_id: f.community_a.id,
      person_id: f.admin.person.id,
      expires: None,
    },
  )
  .await?;
  let admin = reload(pool, &f.admin).await?;
  assert_eq!(
    http_error(get_post(&context, &admin, missing_post_report).await).await,
    http_error(get_post(&context, &admin, f.post_report_a.id).await).await
  );
  assert_eq!(
    Some(LemmyErrorType::CouldntFindCommentReport),
    error_of(get_comment(&context, &admin, f.comment_report_a.id).await)
  );
  assert!(!post_report_listed(pool, &admin, f.post_report_a.id).await?);
  assert!(!comment_report_listed(pool, &admin, f.comment_report_a.id).await?);
  assert_eq!(0, report_counts(pool, &admin, &f.community_a).await?);
  // Reports of other communities stay visible
  assert_eq!(
    f.post_report_b.id,
    get_post(&context, &admin, f.post_report_b.id).await?
  );

  // Site banned or deleted moderators and admins are rejected before any report is read, so
  // the answer doesn't depend on the id
  let site_banned = PersonUpdateForm {
    banned: Some(true),
    ..Default::default()
  };
  let deleted = PersonUpdateForm {
    deleted: Some(true),
    ..Default::default()
  };
  for (user, form, expected) in [
    (&f.mod_a, &site_banned, LemmyErrorType::SiteBan),
    (&f.mod_b, &deleted, LemmyErrorType::Deleted),
    (&f.admin, &deleted, LemmyErrorType::Deleted),
    (&f.admin, &site_banned, LemmyErrorType::SiteBan),
  ] {
    Person::update(pool, user.person.id, form).await?;
    let user = reload(pool, user).await?;
    for report_id in [f.post_report_a.id, f.post_report_b.id, missing_post_report] {
      assert_eq!(
        Some(expected.clone()),
        error_of(get_post(&context, &user, report_id).await)
      );
    }
    for report_id in [f.comment_report_a.id, missing_comment_report] {
      assert_eq!(
        Some(expected.clone()),
        error_of(get_comment(&context, &user, report_id).await)
      );
    }
    assert_eq!(
      Some(expected.clone()),
      error_of(get_pm(&context, &user, f.pm_report.id).await)
    );
  }

  Instance::delete(pool, f.instance.id).await?;
  Ok(())
}

#[tokio::test]
#[serial]
async fn test_get_single_report_requires_login() -> LemmyResult<()> {
  let config = LemmyContext::init_test_federation_config().await;
  let app = init_service(
    App::new()
      .wrap(FederationMiddleware::new(config))
      .route("/post/report", web::get().to(get_post_report))
      .route("/comment/report", web::get().to(get_comment_report))
      .route("/private_message/report", web::get().to(get_pm_report)),
  )
  .await;

  for uri in [
    "/post/report?report_id=1",
    "/comment/report?report_id=1",
    "/private_message/report?report_id=1",
  ] {
    let res = call_service(&app, TestRequest::get().uri(uri).to_request()).await;
    assert_eq!(StatusCode::UNAUTHORIZED, res.status(), "{uri}");
  }

  // The id must be a number
  let res = call_service(
    &app,
    TestRequest::get()
      .uri("/post/report?report_id=1%20OR%201=1")
      .to_request(),
  )
  .await;
  assert_eq!(StatusCode::BAD_REQUEST, res.status());
  Ok(())
}
