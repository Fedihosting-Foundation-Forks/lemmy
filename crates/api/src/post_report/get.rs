use activitypub_federation::config::Data;
use actix_web::web::{Json, Query};
use lemmy_api_common::{
  context::LemmyContext,
  post::{GetPostReport, PostReportResponse},
  utils::check_community_mod_of_any_or_admin_action,
};
use lemmy_db_views::{post_report_view::PostReportQuery, structs::LocalUserView};
use lemmy_utils::error::{LemmyErrorType, LemmyResult};

/// Gets a single post report.
///
/// Uses the same checks and the same query as `list_post_reports`, filtered to one id: only
/// admins and moderators may call this, moderators only get reports of communities they moderate
/// and are not banned from. A report the caller may not see is not returned by the query, so it
/// gets the same error as a report that does not exist and report ids can't be probed.
#[tracing::instrument(skip(context))]
pub async fn get_post_report(
  data: Query<GetPostReport>,
  context: Data<LemmyContext>,
  local_user_view: LocalUserView,
) -> LemmyResult<Json<PostReportResponse>> {
  check_community_mod_of_any_or_admin_action(&local_user_view, &mut context.pool()).await?;

  let post_report_view = PostReportQuery {
    report_id: Some(data.report_id),
    ..Default::default()
  }
  .list(&mut context.pool(), &local_user_view)
  .await?
  .into_iter()
  .next()
  .ok_or(LemmyErrorType::CouldntFindPostReport)?;

  Ok(Json(PostReportResponse { post_report_view }))
}
