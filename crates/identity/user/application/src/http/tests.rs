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
