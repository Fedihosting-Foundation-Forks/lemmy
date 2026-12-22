use activitypub_federation::config::Data;
use actix_web::web::{Json, Query};
use lemmy_api_common::{
  comment::{CommentReportResponse, GetCommentReport},
  context::LemmyContext,
  utils::check_community_mod_of_any_or_admin_action,
};
use lemmy_db_views::{comment_report_view::CommentReportQuery, structs::LocalUserView};
use lemmy_utils::error::{LemmyErrorType, LemmyResult};

/// Gets a single comment report.
///
/// Uses the same checks and the same query as `list_comment_reports`, filtered to one id: only
/// admins and moderators may call this, moderators only get reports of communities they moderate
/// and are not banned from. A report the caller may not see is not returned by the query, so it
/// gets the same error as a report that does not exist and report ids can't be probed.
#[tracing::instrument(skip(context))]
pub async fn get_comment_report(
  data: Query<GetCommentReport>,
  context: Data<LemmyContext>,
  local_user_view: LocalUserView,
) -> LemmyResult<Json<CommentReportResponse>> {
  check_community_mod_of_any_or_admin_action(&local_user_view, &mut context.pool()).await?;

  let comment_report_view = CommentReportQuery {
    report_id: Some(data.report_id),
    ..Default::default()
  }
  .list(&mut context.pool(), &local_user_view)
  .await?
  .into_iter()
  .next()
  .ok_or(LemmyErrorType::CouldntFindCommentReport)?;

  Ok(Json(CommentReportResponse {
    comment_report_view,
  }))
}
