use shared_domain::BusError;
use shared_domain::port::storage::StorageError;
use user_domain::avatar::AvatarError;
use user_domain::session::SessionStoreError;
use user_domain::user::UserRepositoryError;

use super::{
    AVATAR_NOT_FOUND, INVALID_AVATAR_CODE, STORAGE_UNAVAILABLE, of_remove, of_serve, of_upload,
};
use crate::command::remove_avatar::RemoveAvatarError;
use crate::command::upload_avatar::UploadAvatarError;
use crate::problem::access_denied;
use crate::query::serve_avatar::ServeAvatarError;

#[test]
fn an_upload_of_a_missing_user_or_another_user_is_404_or_403() {
    assert_eq!(
        of_upload(BusError::Handler(UploadAvatarError::NotFound)).status,
        404
    );
    assert_eq!(
        of_upload(BusError::Handler(UploadAvatarError::Forbidden)),
        access_denied()
    );
}

#[test]
fn a_refused_upload_is_422_with_the_translated_reason_and_the_code() {
    let problem = of_upload(BusError::Handler(UploadAvatarError::Invalid(
        AvatarError::NotAccepted,
    )));
    assert_eq!(problem.status, 422);
    let translation = problem.translation().expect("a translated detail");
    assert_eq!(translation.key, "error.invalid-avatar");
    assert_eq!(problem.code(), Some(INVALID_AVATAR_CODE));
}

#[test]
fn a_store_or_encoder_failure_on_upload_is_503() {
    let encoding = of_upload(BusError::Handler(UploadAvatarError::EncodingFailed));
    assert_eq!((encoding.status, encoding.detail.as_deref()), (503, None));
    let storage = of_upload(BusError::Handler(UploadAvatarError::Storage(
        StorageError::new("down"),
    )));
    assert_eq!((storage.status, storage.detail.as_deref()), (503, None));
}

#[test]
fn a_user_store_failure_or_a_missing_handler_is_the_500_problem() {
    let users = of_upload(BusError::Handler(UploadAvatarError::Users(
        UserRepositoryError::Unavailable,
    )));
    assert_eq!(users.status, 500);
    let missing = of_upload(BusError::NotRegistered {
        message: "UploadAvatar",
    });
    assert_eq!(missing.status, 500);
}

#[test]
fn a_removal_answers_404_403_or_500() {
    assert_eq!(
        of_remove(BusError::Handler(RemoveAvatarError::NotFound)).status,
        404
    );
    assert_eq!(
        of_remove(BusError::Handler(RemoveAvatarError::Forbidden)),
        access_denied()
    );
    assert_eq!(
        of_remove(BusError::Handler(RemoveAvatarError::Users(
            UserRepositoryError::Unavailable
        )))
        .status,
        500
    );
    assert_eq!(
        of_remove(BusError::NotRegistered {
            message: "RemoveAvatar"
        })
        .status,
        500
    );
}

#[test]
fn a_read_answers_the_404_and_503_documents_of_the_php_service() {
    let missing = of_serve(BusError::Handler(ServeAvatarError::NotFound));
    assert_eq!(
        (missing.status, missing.detail.as_deref()),
        (404, Some(AVATAR_NOT_FOUND))
    );
    let down = of_serve(BusError::Handler(ServeAvatarError::Unavailable(
        StorageError::new("down"),
    )));
    assert_eq!(
        (down.status, down.detail.as_deref()),
        (503, Some(STORAGE_UNAVAILABLE))
    );
    assert_eq!(
        of_serve(BusError::NotRegistered {
            message: "ServeAvatar"
        })
        .status,
        500
    );
}

#[test]
fn an_ended_session_is_401_and_a_session_store_that_fails_is_500() {
    let upload = of_upload(BusError::Handler(UploadAvatarError::Unauthenticated));
    let removal = of_remove(BusError::Handler(RemoveAvatarError::Unauthenticated));
    assert_eq!((upload.status, removal.status), (401, 401));
    let upload = of_upload(BusError::Handler(UploadAvatarError::Sessions(
        SessionStoreError,
    )));
    let removal = of_remove(BusError::Handler(RemoveAvatarError::Sessions(
        SessionStoreError,
    )));
    assert_eq!((upload.status, removal.status), (500, 500));
}
