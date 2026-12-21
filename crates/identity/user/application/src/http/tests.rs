use std::sync::Arc;

use serde_json::Value;
use shared_domain::QueryBus;

use super::router;

fn document() -> Value {
    let (_router, document) = router::<Arc<dyn QueryBus>>().split_for_parts();
    serde_json::to_value(document).unwrap()
}

#[test]
fn the_router_documents_the_two_read_operations() {
    let document = document();
    let paths = document["paths"].as_object().unwrap();

    assert_eq!(paths.len(), 2);
    assert_eq!(
        paths["/users"]["get"]["operationId"],
        "api_users_get_collection"
    );
    assert_eq!(
        paths["/users/{id}"]["get"]["operationId"],
        "api_users_id_get"
    );
}

#[test]
fn the_collection_documents_its_paging_parameters() {
    let document = document();
    let parameters = document["paths"]["/users"]["get"]["parameters"]
        .as_array()
        .unwrap();
    let names: Vec<&str> = parameters
        .iter()
        .map(|parameter| parameter["name"].as_str().unwrap())
        .collect();

    assert_eq!(names, ["page", "itemsPerPage", "partial"]);
    assert_eq!(parameters[1]["schema"]["maximum"], 100);
    assert_eq!(parameters[1]["schema"]["default"], 30);
}

#[test]
fn the_item_documents_its_identifier_and_the_statuses() {
    let document = document();
    let operation = &document["paths"]["/users/{id}"]["get"];

    assert_eq!(operation["parameters"][0]["name"], "id");
    assert_eq!(operation["parameters"][0]["schema"]["format"], "uuid");
    let mut statuses: Vec<&str> = operation["responses"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    statuses.sort_unstable();
    assert_eq!(
        statuses,
        ["200", "401", "403", "404", "406", "500", "default"]
    );
}

#[test]
fn only_an_inline_body_of_a_named_post_or_delete_operation_is_made_optional() {
    use utoipa::openapi::path::{OperationBuilder, PathItem};
    use utoipa::openapi::request_body::RequestBodyBuilder;
    use utoipa::openapi::{Ref, RefOr, Required};

    use super::optional_bodies;

    let required = || {
        Some(
            RequestBodyBuilder::new()
                .required(Some(Required::True))
                .build(),
        )
    };
    let post = |request_body| {
        PathItem::new(
            utoipa::openapi::HttpMethod::Post,
            OperationBuilder::new().request_body(request_body).build(),
        )
    };
    let mut router = utoipa_axum::router::OpenApiRouter::<()>::new();
    let paths = &mut router.get_openapi_mut().paths.paths;
    paths.insert("/named".to_owned(), post(required()));
    paths.insert("/other".to_owned(), post(required()));
    let mut referenced = post(required());
    referenced.post.as_mut().unwrap().request_body =
        Some(RefOr::Ref(Ref::new("#/components/requestBodies/Shared")));
    paths.insert("/referenced".to_owned(), referenced);
    paths.insert(
        "/read".to_owned(),
        PathItem::new(
            utoipa::openapi::HttpMethod::Get,
            OperationBuilder::new().request_body(required()).build(),
        ),
    );

    paths.insert(
        "/removal".to_owned(),
        PathItem::new(
            utoipa::openapi::HttpMethod::Delete,
            OperationBuilder::new().request_body(required()).build(),
        ),
    );

    let document = optional_bodies(router, &["/named", "/referenced", "/read", "/removal"])
        .get_openapi()
        .clone();
    let document = serde_json::to_value(document).unwrap();

    assert!(document["paths"]["/named"]["post"]["requestBody"].is_object());
    assert!(document["paths"]["/named"]["post"]["requestBody"]["required"].is_null());
    assert!(document["paths"]["/removal"]["delete"]["requestBody"]["required"].is_null());
    assert_eq!(
        document["paths"]["/read"]["get"]["requestBody"]["required"],
        true
    );
    assert_eq!(
        document["paths"]["/other"]["post"]["requestBody"]["required"],
        true
    );
    assert!(document["paths"]["/referenced"]["post"]["requestBody"]["$ref"].is_string());
}
