mod files;

use std::fs;

use files::{mode, open, path, temporary, write};
use pirap_application::ports::{DocumentStore, SaveRequest, SecretChanges};
use pirap_application::save_guard;
use pirap_domain::request::{Body, FormValue};
use pirap_domain::{Document, SecretSlot, SecretValue};

const WRITTEN_BY_HAND: &str = "pirap: 1
name: Create order
method: POST
url: '{{base}}/orders/:id'
path_variables:
- name: id
  value: 7
headers:
- name: X-Version
  value: 1.10
  colour: red
auth:
  type: bearer
  future: kept
body:
  kind: form_data
  rows:
  - name: qty
    value: 3000
  - name: receipt
    file: files/receipt.pdf
  future: kept
settings:
  http: '1.1'
  proxy:
    custom:
      url: http://127.0.0.1:8888
      future: kept
  future: kept
future:
  deep: [1, 2]
";

#[test]
fn a_request_written_by_hand_is_read_and_what_a_newer_app_wrote_survives_a_save() {
    let folder = temporary();
    let file = folder
        .path()
        .join("pirap/collections/orders/new/create.yaml");
    write(&file, WRITTEN_BY_HAND);
    let documents = open(folder.path()).documents;
    let place = path("collections/orders/new/create.yaml");
    assert_eq!(
        documents.list().unwrap().documents,
        std::slice::from_ref(&place)
    );
    let loaded = documents.load(&place).unwrap();
    let Document::Request(mut request) = loaded.document else {
        panic!("a request is read");
    };
    assert_eq!(request.path_variables[0].value, "7");
    assert_eq!(request.headers[0].value, "1.10");
    let Body::FormData { rows, .. } = &request.body else {
        panic!("{:?}", request.body);
    };
    assert_eq!(rows[0].value, FormValue::Value("3000".to_owned()));
    request.method = "PUT".to_owned();
    let slot = SecretSlot::parse("auth/token").unwrap();
    let saved = Document::Request(request);
    let hash = documents.save(SaveRequest {
        path: place.clone(),
        document: save_guard::clear(saved.clone()),
        secrets: SecretChanges {
            set: [(slot.clone(), SecretValue::new("hunter2"))].into(),
            ..SecretChanges::default()
        },
        base: Some(loaded.hash),
    });
    hash.unwrap();
    let yaml = fs::read_to_string(&file).unwrap();
    assert_eq!(yaml.matches("future").count(), 5, "{yaml}");
    assert!(yaml.contains("colour: red"), "{yaml}");
    assert!(!yaml.contains("hunter2"), "{yaml}");
    let again = open(folder.path()).documents.load(&place).unwrap();
    assert_eq!(again.document, saved);
    assert_eq!(again.secrets[&slot].expose(), "hunter2");
    assert_eq!(mode(&file.with_extension("secret")), 0o600);
}
