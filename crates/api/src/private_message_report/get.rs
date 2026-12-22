use activitypub_federation::config::Data;
use actix_web::web::{Json, Query};
use lemmy_api_common::{
  context::LemmyContext,
  private_message::{GetPrivateMessageReport, PrivateMessageReportResponse},
  utils::is_admin,
};
use lemmy_db_views::structs::{LocalUserView, PrivateMessageReportView};
use lemmy_utils::error::{LemmyErrorType, LemmyResult};

/// Gets a single private message report. Admins only, like `list_pm_reports`.
#[tracing::instrument(skip(context))]
pub async fn get_pm_report(
  data: Query<GetPrivateMessageReport>,
  context: Data<LemmyContext>,
  local_user_view: LocalUserView,
) -> LemmyResult<Json<PrivateMessageReportResponse>> {
  is_admin(&local_user_view)?;

  let private_message_report_view =
    PrivateMessageReportView::read(&mut context.pool(), data.report_id)
      .await?
      .ok_or(LemmyErrorType::CouldntFindPrivateMessageReport)?;

  Ok(Json(PrivateMessageReportResponse {
    private_message_report_view,
  }))
}
