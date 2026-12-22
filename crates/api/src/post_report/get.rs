use crate::check_report_read_access;
use activitypub_federation::config::Data;
use actix_web::web::{Json, Query};
use lemmy_api_common::{
  context::LemmyContext,
  post::{GetPostReport, PostReportResponse},
  utils::check_community_mod_of_any_or_admin_action,
};
use lemmy_db_views::structs::{LocalUserView, PostReportView};
use lemmy_utils::error::{LemmyErrorType, LemmyResult};

/// Gets a single post report.
///
/// Like `list_post_reports`, only admins and moderators may call this. Moderators only get reports
/// of communities they moderate and are not banned from. A report the caller may not see gets the
/// same error as a report that does not exist, so report ids can't be probed.
#[tracing::instrument(skip(context))]
pub async fn get_post_report(
  data: Query<GetPostReport>,
  context: Data<LemmyContext>,
  local_user_view: LocalUserView,
) -> LemmyResult<Json<PostReportResponse>> {
  check_community_mod_of_any_or_admin_action(&local_user_view, &mut context.pool()).await?;

  let person_id = local_user_view.person.id;
  let post_report_view = PostReportView::read(&mut context.pool(), data.report_id, person_id)
    .await?
    .ok_or(LemmyErrorType::CouldntFindPostReport)?;

  check_report_read_access(
    &local_user_view,
    post_report_view.community.id,
    LemmyErrorType::CouldntFindPostReport,
    &mut context.pool(),
  )
  .await?;

  Ok(Json(PostReportResponse { post_report_view }))
}
