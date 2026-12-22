use crate::check_report_read_access;
use activitypub_federation::config::Data;
use actix_web::web::{Json, Query};
use lemmy_api_common::{
  comment::{CommentReportResponse, GetCommentReport},
  context::LemmyContext,
  utils::check_community_mod_of_any_or_admin_action,
};
use lemmy_db_views::structs::{CommentReportView, LocalUserView};
use lemmy_utils::error::{LemmyErrorType, LemmyResult};

/// Gets a single comment report.
///
/// Like `list_comment_reports`, only admins and moderators may call this. Moderators only get
/// reports of communities they moderate and are not banned from. A report the caller may not see
/// gets the same error as a report that does not exist, so report ids can't be probed.
#[tracing::instrument(skip(context))]
pub async fn get_comment_report(
  data: Query<GetCommentReport>,
  context: Data<LemmyContext>,
  local_user_view: LocalUserView,
) -> LemmyResult<Json<CommentReportResponse>> {
  check_community_mod_of_any_or_admin_action(&local_user_view, &mut context.pool()).await?;

  let person_id = local_user_view.person.id;
  let comment_report_view = CommentReportView::read(&mut context.pool(), data.report_id, person_id)
    .await?
    .ok_or(LemmyErrorType::CouldntFindCommentReport)?;

  check_report_read_access(
    &local_user_view,
    comment_report_view.community.id,
    LemmyErrorType::CouldntFindCommentReport,
    &mut context.pool(),
  )
  .await?;

  Ok(Json(CommentReportResponse {
    comment_report_view,
  }))
}
