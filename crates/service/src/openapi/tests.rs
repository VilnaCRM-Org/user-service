use rstest::rstest;
use serde_json::{Value, json};

use super::*;

fn json_document() -> Value {
    serde_json::to_value(document()).unwrap()
}

#[rstest]
#[case(
    "/api/health",
    "get",
    "api_health_get",
    "HealthCheck",
    ("Checks the health of the service.", "Returns 204 when the database and the cache respond and the key files are readable and not empty. The message broker is not checked: events wait in the outbox. Returns a 500 problem document that lists every failing dependency otherwise.", "204 500 default")
)]
#[case(
    "/api/users",
    "get",
    "api_users_get_collection",
    "User",
    ("Retrieves the collection of User resources.", "Retrieves the collection of User resources.", "200 400 401 403 406 500 default")
)]
#[case(
    "/api/users/{id}",
    "get",
    "api_users_id_get",
    "User",
    ("Retrieves a User resource.", "Retrieves a User resource.", "200 401 403 404 406 500 default")
)]
fn documents_every_operation(
    #[case] path: &str,
    #[case] method: &str,
    #[case] operation_id: &str,
    #[case] tag: &str,
    #[case] texts: (&str, &str, &str),
) {
    let (summary, description, statuses) = texts;
    let json = json_document();
    let operation = &json["paths"][path][method];

    assert_eq!(operation["operationId"], operation_id);
    assert_eq!(operation["tags"], json!([tag]));
    assert_eq!(operation["summary"], summary);
    assert_eq!(operation["description"], description);
    let mut documented: Vec<&str> = operation["responses"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    documented.sort_unstable();
    assert_eq!(documented, statuses.split(' ').collect::<Vec<_>>());
    assert_eq!(
        operation["responses"]["default"]["description"],
        "Problem response."
    );
    assert_eq!(
        operation["responses"]["default"]["content"]["application/problem+json"]["schema"]["$ref"],
        "#/components/schemas/Problem"
    );
}

#[rstest]
#[case(
    "/api/2fa/setup",
    "post",
    "setup_2fa_http",
    "Authentication",
    ("Set up two-factor authentication", "Generates a TOTP secret and provisioning URI for the authenticated user. Requires a confirmed account (an unconfirmed one answers 403, `account_unconfirmed`) and a recent sign-in (an older session answers 403, `Re-authentication required.`).", "200 400 401 403 409 500")
)]
#[case(
    "/api/2fa/confirm",
    "post",
    "confirm_2fa_http",
    "Authentication",
    ("Confirm two-factor authentication setup", "Validates TOTP code, enables 2FA, generates recovery codes, and revokes other sessions.", "200 400 401 403 409 415 422 500 503")
)]
#[case(
    "/api/2fa/disable",
    "post",
    "disable_2fa_http",
    "Authentication",
    ("Disable two-factor authentication", "Verifies TOTP or recovery code, disables 2FA, clears secret, and deletes all recovery codes.", "204 400 401 403 415 422 423 500 503")
)]
#[case(
    "/api/2fa/recovery-codes",
    "post",
    "regenerate_recovery_codes_http",
    "Authentication",
    ("Regenerate recovery codes", "Invalidates all existing recovery codes and generates 8 new ones. Requires recent authentication (sudo mode).", "200 400 401 403 500 503")
)]
fn documents_the_two_factor_operations(
    #[case] path: &str,
    #[case] method: &str,
    #[case] operation_id: &str,
    #[case] tag: &str,
    #[case] texts: (&str, &str, &str),
) {
    let (summary, description, statuses) = texts;
    let json = json_document();
    let operation = &json["paths"][path][method];

    assert_eq!(operation["operationId"], operation_id);
    assert_eq!(operation["tags"], json!([tag]));
    assert_eq!(operation["summary"], summary);
    assert_eq!(operation["description"], description);
    let mut documented: Vec<&str> = operation["responses"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    documented.sort_unstable();
    assert_eq!(documented, statuses.split(' ').collect::<Vec<_>>());
    assert_eq!(
        operation["responses"]["500"]["content"]["application/problem+json"]["schema"]["$ref"],
        "#/components/schemas/Problem"
    );
}

#[test]
fn documents_the_deletion_of_a_user_as_the_snapshot_does() {
    let json = json_document();
    let operation = &json["paths"]["/api/users/{id}"]["delete"];

    assert_eq!(operation["operationId"], "api_users_id_delete");
    assert_eq!(operation["tags"], json!(["User"]));
    assert_eq!(operation["summary"], "Removes the User resource.");
    assert_eq!(
        operation["description"],
        "Removes the User resource. Requires a recent sign-in (older than the sudo-mode window answers 403, `Re-authentication required.`) and, when two-factor authentication is enabled, a valid `twoFactorCode` in the optional JSON body (a missing code answers 403, a wrong one 401, `Invalid two-factor code.`)."
    );
    assert_eq!(
        operation["requestBody"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/StepUpBody"
    );
    let mut documented: Vec<&str> = operation["responses"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    documented.sort_unstable();
    assert_eq!(
        documented,
        ["204", "401", "403", "404", "423", "500", "503"]
    );
}

#[test]
fn documents_exactly_the_implemented_operations() {
    let json = json_document();
    let mut operations = Vec::new();
    for (path, item) in json["paths"].as_object().unwrap() {
        for method in item.as_object().unwrap().keys() {
            operations.push(format!("{method} {path}"));
        }
    }

    assert_eq!(
        operations,
        [
            "post /api/2fa/confirm",
            "post /api/2fa/disable",
            "post /api/2fa/recovery-codes",
            "post /api/2fa/setup",
            "get /api/auth/social/{provider}",
            "get /api/auth/social/{provider}/callback",
            "get /api/avatars/{key}",
            "get /api/health",
            "get /api/oauth/authorize",
            "post /api/oauth/token",
            "get /api/passkeys",
            "post /api/passkeys/register/complete",
            "post /api/passkeys/register/options",
            "post /api/passkeys/signin/complete",
            "post /api/passkeys/signin/options",
            "post /api/passkeys/signup/complete",
            "post /api/passkeys/signup/options",
            "delete /api/passkeys/{id}",
            "post /api/reset-password",
            "post /api/reset-password/confirm",
            "post /api/signin",
            "post /api/signin/2fa",
            "post /api/signout",
            "post /api/signout/all",
            "post /api/social-identities/{provider}/link",
            "post /api/token",
            "get /api/users",
            "post /api/users",
            "post /api/users/batch",
            "patch /api/users/confirm",
            "delete /api/users/{id}",
            "get /api/users/{id}",
            "patch /api/users/{id}",
            "put /api/users/{id}",
            "delete /api/users/{id}/avatar",
            "post /api/users/{id}/avatar",
            "post /api/users/{id}/resend-confirmation-email"
        ]
    );
}

#[test]
fn leaves_the_liveness_route_and_the_docs_routes_out() {
    let json = json_document();
    let paths = json["paths"].as_object().unwrap();

    assert!(!paths.contains_key("/ping"));
    assert!(paths.keys().all(|path| !path.starts_with("/api/docs")));
    assert!(!paths.keys().any(|path| path.contains("graphql")));
}

#[test]
fn carries_the_service_identity_and_the_contract_version() {
    let info = &json_document()["info"];

    assert_eq!(json_document()["openapi"], "3.1.0");
    assert_eq!(
        info["title"],
        concat!(env!("CARGO_PKG_DESCRIPTION"), " API")
    );
    assert_eq!(
        info["description"],
        format!(
            "This API provides endpoints to manage {} data within VilnaCRM.",
            env!("CARGO_PKG_DESCRIPTION")
        )
    );
    assert_eq!(info["version"], "1.0.0");
    assert_eq!(info["version"], API_VERSION);
    assert_eq!(
        info["contact"],
        json!({
            "name": "VilnaCRM Support",
            "url": env!("CARGO_PKG_REPOSITORY"),
            "email": "support@vilnacrm.com",
        })
    );
    assert_eq!(
        info["license"],
        json!({
            "name": "CC0-1.0",
            "url": "https://creativecommons.org/publicdomain/zero/1.0/",
        })
    );
}

#[test]
fn the_identity_comes_from_the_package_manifest_and_is_never_empty() {
    assert_ne!(env!("CARGO_PKG_DESCRIPTION"), "");
    assert!(env!("CARGO_PKG_REPOSITORY").starts_with("https://"));
}

#[test]
fn carries_the_server_the_tags_and_no_security_scheme() {
    let json = json_document();

    assert_eq!(
        json["servers"],
        json!([{ "url": "/", "description": "Current host" }])
    );
    assert_eq!(
        json["tags"],
        json!([
            { "name": "Authentication", "description": "Authentication and two-factor endpoints" },
            { "name": "HealthCheck", "description": "Runtime health-check endpoints." },
            { "name": "User", "description": "User account management operations" },
            { "name": "User reset password", "description": "Password reset workflows" },
            { "name": "OAuth", "description": "OAuth 2.0 authorization and token endpoints" },
        ])
    );
    assert!(json["components"].get("securitySchemes").is_none());
    assert!(json.get("security").is_none());
}

#[test]
fn defines_exactly_the_problem_and_the_user_schemas() {
    let json = json_document();
    let schemas = json["components"]["schemas"].as_object().unwrap();

    let names: Vec<&str> = schemas.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "DependencyFailure",
            "EmptyResponse.CompleteTwoFactorDto",
            "EmptyResponse.ConfirmPasswordResetDto",
            "EmptyResponse.ConfirmTwoFactorDto",
            "EmptyResponse.DisableTwoFactorDto",
            "EmptyResponse.PasskeyRegistrationCompleteDto",
            "EmptyResponse.PasskeyRegistrationOptionsDto",
            "EmptyResponse.PasskeySignInCompleteDto",
            "EmptyResponse.PasskeySignInOptionsDto",
            "EmptyResponse.PasskeySignUpCompleteDto",
            "EmptyResponse.PasskeySignUpOptionsDto",
            "EmptyResponse.RefreshTokenDto",
            "EmptyResponse.RegenerateRecoveryCodesDto",
            "EmptyResponse.RequestPasswordResetDto",
            "EmptyResponse.SetupTwoFactorDto",
            "EmptyResponse.SignInDto",
            "EmptyResponse.SignOutAllDto",
            "EmptyResponse.SignOutDto",
            "OwnUserOutput",
            "PasskeyOutput",
            "Problem",
            "SocialConflictProblem",
            "SocialLinkProblem",
            "SocialProblem",
            "SocialRejectionProblem",
            "StepUpBody",
            "User.ConfirmUserDto.jsonMergePatch",
            "User.RetryDto",
            "User.UserPatchDto.jsonMergePatch",
            "User.UserPutDto",
            "User.UserRegisterBatchDto",
            "User.UserRegisterBatchEntryDto",
            "User.UserRegisterDto",
            "UserOutput",
            "ValidationProblem",
            "Violation"
        ]
    );
}

#[test]
fn the_yaml_is_the_document_in_yaml() {
    let text = yaml().unwrap();

    assert!(text.starts_with("openapi: 3.1.0\n"));
    assert!(text.contains("operationId: api_health_get\n"));
    assert!(text.ends_with('\n'));
}

#[test]
fn twenty_generations_are_byte_identical() {
    let first = yaml().unwrap();

    for _ in 0..20 {
        assert_eq!(yaml().unwrap(), first);
    }
}

#[test]
fn an_export_error_names_the_document_and_keeps_its_cause() {
    let cause = std::io::Error::other("disk on fire");

    let error = ExportError::new(cause);

    assert_eq!(
        error.to_string(),
        "the OpenAPI document could not be serialised"
    );
    let source = std::error::Error::source(&error).unwrap();
    assert_eq!(source.to_string(), "disk on fire");
}

#[rstest::rstest]
#[case(
    "/api/auth/social/{provider}",
    "oauth_social_initiate_get",
    "Start social OAuth flow",
    "302 400 500 503 default"
)]
#[case(
    "/api/auth/social/{provider}/callback",
    "oauth_social_callback_get",
    "Handle social OAuth callback",
    "200 302 400 409 422 423 500 503"
)]
fn documents_the_social_sign_in_operations_as_the_snapshot_does(
    #[case] path: &str,
    #[case] operation_id: &str,
    #[case] summary: &str,
    #[case] statuses: &str,
) {
    let json = json_document();
    let operation = &json["paths"][path]["get"];

    assert_eq!(operation["operationId"], operation_id);
    assert_eq!(operation["tags"], json!(["OAuth"]));
    assert_eq!(operation["summary"], summary);
    let mut documented: Vec<&str> = operation["responses"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    documented.sort_unstable();
    assert_eq!(documented, statuses.split(' ').collect::<Vec<_>>());
}

#[test]
fn documents_the_start_of_a_social_link_as_the_snapshot_does() {
    let json = json_document();
    let operation = &json["paths"]["/api/social-identities/{provider}/link"]["post"];

    assert_eq!(operation["operationId"], "social_link_start_post");
    assert_eq!(operation["tags"], json!(["OAuth"]));
    let mut documented: Vec<&str> = operation["responses"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    documented.sort_unstable();
    assert_eq!(
        documented,
        [
            "200", "400", "401", "403", "409", "422", "423", "429", "500", "503"
        ]
    );
    let schema = &operation["responses"]["200"]["content"]["application/json"]["schema"];
    assert_eq!(schema["properties"]["authorization_url"]["format"], "uri");
    assert_eq!(schema["required"], json!(["authorization_url"]));
}

/// The operations whose handler reads a JSON body through the shared extractor, which answers 415
/// for any other media type.
const JSON_BODY_OPERATIONS: [(&str, &str); 15] = [
    ("/api/users", "post"),
    ("/api/users/batch", "post"),
    ("/api/users/confirm", "patch"),
    ("/api/reset-password", "post"),
    ("/api/reset-password/confirm", "post"),
    ("/api/signin", "post"),
    ("/api/signin/2fa", "post"),
    ("/api/token", "post"),
    ("/api/2fa/confirm", "post"),
    ("/api/2fa/disable", "post"),
    ("/api/passkeys/signup/options", "post"),
    ("/api/passkeys/signup/complete", "post"),
    ("/api/passkeys/signin/options", "post"),
    ("/api/passkeys/signin/complete", "post"),
    ("/api/passkeys/register/complete", "post"),
];

#[test]
fn documents_the_415_problem_of_every_json_body_operation() {
    let json = json_document();
    for (path, method) in JSON_BODY_OPERATIONS {
        let response = &json["paths"][path][method]["responses"]["415"];

        assert_eq!(response["description"], "Unsupported media type", "{path}");
        assert_eq!(
            response["content"]["application/problem+json"]["schema"]["$ref"],
            "#/components/schemas/Problem",
            "{method} {path}"
        );
    }
}

#[test]
fn documents_the_problem_401_of_the_authorize_operation_next_to_the_oauth_error() {
    let json = json_document();
    let content = &json["paths"]["/api/oauth/authorize"]["get"]["responses"]["401"]["content"];

    assert_eq!(
        content["application/problem+json"]["schema"]["$ref"],
        "#/components/schemas/Problem"
    );
    assert!(content["application/json"]["schema"].is_object());
}

#[test]
fn the_problem_document_requires_what_the_php_contract_requires_of_every_problem() {
    let json = json_document();

    assert_eq!(
        json["components"]["schemas"]["Problem"]["required"],
        json!(["type", "title", "status", "detail"])
    );
    assert_eq!(
        json["components"]["schemas"]["Problem"]["properties"]["detail"]["type"],
        "string"
    );
}

#[test]
fn the_validation_problem_requires_its_violations() {
    let json = json_document();

    assert_eq!(
        json["components"]["schemas"]["ValidationProblem"]["required"],
        json!(["type", "title", "status", "detail", "violations"])
    );
}

/// Every operation of the PHP contract (`origin/main`, before the rewrite): the path, the method
/// and the `operationId`.
const PHP_OPERATIONS: [(&str, &str, &str); 35] = [
    ("/api/2fa/confirm", "post", "confirm_2fa_http"),
    ("/api/2fa/disable", "post", "disable_2fa_http"),
    (
        "/api/2fa/recovery-codes",
        "post",
        "regenerate_recovery_codes_http",
    ),
    ("/api/2fa/setup", "post", "setup_2fa_http"),
    (
        "/api/passkeys/register/complete",
        "post",
        "passkey_register_complete_http",
    ),
    (
        "/api/passkeys/register/options",
        "post",
        "passkey_register_options_http",
    ),
    (
        "/api/passkeys/signin/complete",
        "post",
        "passkey_signin_complete_http",
    ),
    (
        "/api/passkeys/signin/options",
        "post",
        "passkey_signin_options_http",
    ),
    (
        "/api/passkeys/signup/complete",
        "post",
        "passkey_signup_complete_http",
    ),
    (
        "/api/passkeys/signup/options",
        "post",
        "passkey_signup_options_http",
    ),
    ("/api/signin", "post", "signin_http"),
    ("/api/signin/2fa", "post", "signin_2fa_http"),
    ("/api/signout", "post", "signout_http"),
    ("/api/signout/all", "post", "signout_all_http"),
    ("/api/token", "post", "refresh_token_http"),
    ("/api/health", "get", "api_health_get"),
    (
        "/api/auth/social/{provider}",
        "get",
        "oauth_social_initiate_get",
    ),
    (
        "/api/auth/social/{provider}/callback",
        "get",
        "oauth_social_callback_get",
    ),
    ("/api/oauth/authorize", "get", "oauth_authorize_get"),
    ("/api/oauth/token", "post", "oauth_token_post"),
    (
        "/api/social-identities/{provider}/link",
        "post",
        "social_link_start_post",
    ),
    ("/api/avatars/{key}", "get", "avatar_serve_get"),
    ("/api/users", "get", "api_users_get_collection"),
    ("/api/users", "post", "create_http"),
    ("/api/users/batch", "post", "create_batch_http"),
    ("/api/users/confirm", "patch", "confirm_http"),
    ("/api/users/{id}", "get", "api_users_id_get"),
    ("/api/users/{id}", "put", "api_users_id_put"),
    ("/api/users/{id}", "delete", "api_users_id_delete"),
    ("/api/users/{id}", "patch", "api_users_id_patch"),
    ("/api/users/{id}/avatar", "post", "upload_avatar_http"),
    ("/api/users/{id}/avatar", "delete", "remove_avatar_http"),
    (
        "/api/users/{id}/resend-confirmation-email",
        "post",
        "api_users_idresend-confirmation-email_post",
    ),
    ("/api/reset-password", "post", "request_password_reset"),
    (
        "/api/reset-password/confirm",
        "post",
        "confirm_password_reset",
    ),
];

#[test]
fn documents_the_35_operations_of_the_php_contract_and_the_hardening_ones_with_their_operation_ids()
{
    let json = json_document();

    for (path, method, operation_id) in PHP_OPERATIONS {
        assert_eq!(
            json["paths"][path][method]["operationId"], operation_id,
            "{method} {path}"
        );
    }
    let documented: usize = json["paths"]
        .as_object()
        .unwrap()
        .values()
        .map(|item| item.as_object().unwrap().len())
        .sum();
    assert_eq!(
        documented,
        PHP_OPERATIONS.len() + HARDENING_OPERATIONS.len()
    );
}

/// The operations the security hardening added to the PHP contract: the path, the method and the
/// `operationId`.
const HARDENING_OPERATIONS: [(&str, &str, &str); 2] = [
    ("/api/passkeys", "get", "passkey_list_http"),
    ("/api/passkeys/{id}", "delete", "passkey_delete_http"),
];

#[test]
fn documents_the_passkey_management_operations_of_the_hardening() {
    let json = json_document();

    for (path, method, operation_id) in HARDENING_OPERATIONS {
        let operation = &json["paths"][path][method];
        assert_eq!(operation["operationId"], operation_id, "{method} {path}");
        assert_eq!(operation["tags"], json!(["Authentication"]), "{path}");
    }
    let statuses = |path: &str, method: &str| {
        let mut documented: Vec<String> = json["paths"][path][method]["responses"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        documented.sort_unstable();
        documented
    };
    assert_eq!(
        statuses("/api/passkeys", "get"),
        ["200", "401", "403", "500"]
    );
    assert_eq!(
        statuses("/api/passkeys/{id}", "delete"),
        ["204", "401", "403", "404", "409", "423", "500"]
    );
    assert_eq!(
        json["paths"]["/api/passkeys/{id}"]["delete"]["requestBody"]["content"]["application/json"]
            ["schema"]["$ref"],
        "#/components/schemas/StepUpBody"
    );
    assert_eq!(
        json["components"]["schemas"]["PasskeyOutput"]["required"],
        json!(["id", "label", "createdAt"])
    );
}

/// The components of the PHP contract that name a request or a response of an operation; the
/// document of the rewrite keeps every one of them.
const PHP_COMPONENTS: [&str; 23] = [
    "EmptyResponse.CompleteTwoFactorDto",
    "EmptyResponse.ConfirmPasswordResetDto",
    "EmptyResponse.ConfirmTwoFactorDto",
    "EmptyResponse.DisableTwoFactorDto",
    "EmptyResponse.PasskeyRegistrationCompleteDto",
    "EmptyResponse.PasskeyRegistrationOptionsDto",
    "EmptyResponse.PasskeySignInCompleteDto",
    "EmptyResponse.PasskeySignInOptionsDto",
    "EmptyResponse.PasskeySignUpCompleteDto",
    "EmptyResponse.PasskeySignUpOptionsDto",
    "EmptyResponse.RefreshTokenDto",
    "EmptyResponse.RegenerateRecoveryCodesDto",
    "EmptyResponse.RequestPasswordResetDto",
    "EmptyResponse.SetupTwoFactorDto",
    "EmptyResponse.SignInDto",
    "EmptyResponse.SignOutAllDto",
    "EmptyResponse.SignOutDto",
    "User.ConfirmUserDto.jsonMergePatch",
    "User.RetryDto",
    "User.UserPatchDto.jsonMergePatch",
    "User.UserPutDto",
    "User.UserRegisterBatchDto",
    "User.UserRegisterDto",
];

#[test]
fn documents_the_components_of_the_php_contract_under_their_names() {
    let json = json_document();
    let schemas = &json["components"]["schemas"];

    for name in PHP_COMPONENTS {
        assert!(schemas[name].is_object(), "{name}");
    }
    // `User-output` of the PHP contract is `UserOutput`; the operation that referenced it still
    // answers with the user.
    assert_eq!(
        json["paths"]["/api/users/{id}/avatar"]["post"]["responses"]["200"]["content"]["application/json"]
            ["schema"]["$ref"],
        "#/components/schemas/UserOutput"
    );
}

#[test]
fn documents_the_response_content_types_of_the_php_contract() {
    let json = json_document();
    let content = |path: &str, method: &str, status: &str| {
        json["paths"][path][method]["responses"][status]["content"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };

    assert_eq!(
        content("/api/auth/social/{provider}/callback", "get", "200"),
        ["application/json"]
    );
    for status in ["400", "409", "422", "503"] {
        assert_eq!(
            content("/api/auth/social/{provider}/callback", "get", status),
            ["application/problem+json"],
            "{status}"
        );
    }
    for status in ["400", "401", "403", "409", "429"] {
        assert_eq!(
            content("/api/social-identities/{provider}/link", "post", status),
            ["application/problem+json"],
            "{status}"
        );
    }
    assert_eq!(content("/api/avatars/{key}", "get", "200"), ["image/webp"]);
    assert_eq!(
        json["paths"]["/api/avatars/{key}"]["get"]["responses"]["200"]["content"]["image/webp"]["schema"],
        json!({"type": "string", "format": "binary", "description": "The bytes of a WebP image."})
    );
}

#[test]
fn the_token_request_documents_no_null_member_as_the_service_refuses_it() {
    let json = json_document();
    let members = &json["paths"]["/api/oauth/token"]["post"]["requestBody"]["content"]["application/json"]
        ["schema"]["properties"];

    for member in [
        "client_id",
        "client_secret",
        "redirect_uri",
        "code",
        "refresh_token",
        "scope",
    ] {
        assert_eq!(members[member]["type"], json!("string"), "{member}");
    }
}

#[rstest]
#[case("/api/signin", "post", &["email", "password"])]
#[case("/api/signin/2fa", "post", &["pendingSessionId", "twoFactorCode"])]
#[case("/api/token", "post", &["refreshToken"])]
#[case("/api/reset-password", "post", &["email"])]
#[case("/api/users/confirm", "patch", &["token"])]
#[case("/api/users", "post", &["email", "initials", "password"])]
#[case("/api/passkeys/signup/options", "post", &["email", "initials"])]
#[case("/api/passkeys/signup/complete", "post", &["challengeId", "credential"])]
#[case("/api/passkeys/signin/complete", "post", &["challengeId", "credential"])]
fn a_member_the_rules_refuse_to_miss_is_required(
    #[case] path: &str,
    #[case] method: &str,
    #[case] required: &[&str],
) {
    let json = json_document();
    let content = &json["paths"][path][method]["requestBody"]["content"];
    let reference = content
        .as_object()
        .unwrap()
        .values()
        .find_map(|media| media["schema"]["$ref"].as_str())
        .unwrap();
    let name = reference.rsplit('/').next().unwrap();

    let mut documented: Vec<&str> = json["components"]["schemas"][name]["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member.as_str().unwrap())
        .collect();
    documented.sort_unstable();
    let mut expected = required.to_vec();
    expected.sort_unstable();
    assert_eq!(documented, expected, "{method} {path}");
}

#[rstest]
#[case("EmptyResponse.PasskeySignUpCompleteDto")]
#[case("EmptyResponse.PasskeySignInCompleteDto")]
fn the_credential_of_a_passkey_is_an_object_with_a_member(#[case] schema: &str) {
    let json = json_document();
    let credential = &json["components"]["schemas"][schema]["properties"]["credential"];

    assert_eq!(credential["type"], "object");
    assert_eq!(credential["minProperties"], 1);
    assert!(credential["description"].is_string());
}

#[test]
fn the_requests_state_the_bounds_the_handlers_enforce() {
    let json = json_document();
    let schemas = &json["components"]["schemas"];
    let token = &schemas["User.ConfirmUserDto.jsonMergePatch"]["properties"]["token"];
    let initials = &schemas["User.UserRegisterDto"]["properties"]["initials"];

    assert_eq!(token["minLength"], 1);
    assert_eq!(token["pattern"], "^[^\\u0000]+$");
    assert_eq!(initials["pattern"], "^(?!\\d)[^\\u0000]*\\S[^\\u0000]*$");
}

#[test]
fn the_social_callback_documents_the_text_parameters_without_the_nul_character() {
    let json = json_document();
    let parameters = json["paths"]["/api/auth/social/{provider}/callback"]["get"]["parameters"]
        .as_array()
        .unwrap();
    let find = |name: &str| parameters.iter().find(|p| p["name"] == name).unwrap();

    for name in ["state", "code", "error"] {
        assert_eq!(
            find(name)["schema"],
            json!({"type": "string", "pattern": "^[^\\u0000]+$"}),
            "{name}"
        );
    }
    assert_eq!(
        find("__Host-oauth_flow_binding")["schema"],
        json!({"type": "string"})
    );
    assert_eq!(find("state")["required"], true);
    assert_eq!(find("__Host-oauth_flow_binding")["in"], "cookie");
    assert_eq!(find("__Host-oauth_flow_binding")["required"], true);
}

#[rstest]
#[case("/api/users/batch", "post", "403 409")]
#[case("/api/users", "post", "406 409")]
#[case("/api/signin", "post", "423 503")]
#[case("/api/passkeys/signin/complete", "post", "423")]
#[case("/api/users/{id}", "delete", "403")]
#[case("/api/users/{id}", "put", "403 406")]
#[case("/api/users/{id}", "patch", "403 406")]
#[case("/api/users/{id}/resend-confirmation-email", "post", "403")]
fn documents_the_statuses_the_doc_comments_of_the_handlers_name(
    #[case] path: &str,
    #[case] method: &str,
    #[case] statuses: &str,
) {
    let json = json_document();
    let responses = &json["paths"][path][method]["responses"];

    for status in statuses.split(' ') {
        assert!(responses[status].is_object(), "{method} {path} {status}");
    }
}

#[rstest]
#[case("/api/2fa/recovery-codes")]
#[case("/api/2fa/setup")]
#[case("/api/passkeys/register/options")]
#[case("/api/signout")]
#[case("/api/signout/all")]
fn an_optional_empty_body_is_the_schema_alone_without_a_null_branch(#[case] path: &str) {
    let json = json_document();
    let body = &json["paths"][path]["post"]["requestBody"];

    assert!(
        body.get("required")
            .is_none_or(|required| required == false)
    );
    for media_type in [
        "application/json",
        "application/ld+json",
        "application/graphql",
    ] {
        let schema = &body["content"][media_type]["schema"];
        assert!(schema["$ref"].is_string(), "{path} {media_type}");
        assert!(schema.get("oneOf").is_none(), "{path} {media_type}");
    }
}

#[test]
fn an_entry_of_a_batch_documents_only_the_members_that_a_batch_accepts() {
    let json = json_document();
    let schemas = &json["components"]["schemas"];

    assert_eq!(
        schemas["User.UserRegisterBatchDto"]["properties"]["users"]["items"]["$ref"],
        "#/components/schemas/User.UserRegisterBatchEntryDto"
    );
    let members: Vec<_> = schemas["User.UserRegisterBatchEntryDto"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert_eq!(members, ["email", "initials", "password"]);
    assert_eq!(
        schemas["User.UserRegisterBatchEntryDto"]["additionalProperties"],
        false
    );
}
