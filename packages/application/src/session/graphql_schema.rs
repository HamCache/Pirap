use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use pirap_domain::graphql::{
    INTROSPECTION_OPERATION, INTROSPECTION_QUERY, MOST_SCHEMA_BYTES, Schema, UnreadableSchema,
};
use pirap_domain::request::{Body, GraphQl};
use pirap_domain::{
    Actor, BranchKey, ContentHash, DocPath, Document, Extra, SecretValue, Timestamp,
};

use super::consent::Gate;
use super::cookies::add_cookies;
use super::dev_log::{AskedBy, RequestOrigin, Traced};
use super::sending::Signing;
use super::{SessionError, WorkspaceSession};
use crate::lock;
use crate::ports::{Answer, Consent, Randomness, SendError, StopSwitch};
use crate::sending::{Around, OnScreen, SendPorts, SendProblem};

const MOST_MESSAGE_CHARS: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSchema {
    pub at: Timestamp,
    pub schema: Arc<Schema>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SchemaProblem {
    #[error(transparent)]
    NotSent(#[from] SendProblem),
    #[error("{0} has no GraphQL body")]
    NotGraphQl(DocPath),
    #[error("{why} (status {status})")]
    Unreadable { status: u16, why: UnreadableSchema },
}

impl From<SessionError> for SchemaProblem {
    fn from(error: SessionError) -> Self {
        Self::NotSent(error.into())
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Server {
    branch: BranchKey,
    url: ContentHash,
}

struct SameBytes([u8; 32]);

impl Randomness for SameBytes {
    fn bytes(&self) -> [u8; 32] {
        self.0
    }
}

fn two_fixed_moments() -> [(Timestamp, SameBytes); 2] {
    let mut other = [1; 32];
    other[..7].fill(0);
    [
        (Timestamp::from_millis(0), SameBytes([0; 32])),
        (Timestamp::from_millis(1000), SameBytes(other)),
    ]
}

#[derive(Default)]
pub(super) struct Schemas(Mutex<BTreeMap<Server, LoadedSchema>>);

fn introspecting(on_screen: &OnScreen) -> Option<OnScreen> {
    let mut asking = on_screen.clone();
    let Document::Request(request) = &mut asking.document else {
        return None;
    };
    if !matches!(request.body, Body::GraphQl(_)) {
        return None;
    }
    "POST".clone_into(&mut request.method);
    request.body = Body::GraphQl(GraphQl {
        query: INTROSPECTION_QUERY.to_owned(),
        variables: String::new(),
        operation: INTROSPECTION_OPERATION.to_owned(),
        extra: Extra::new(),
    });
    Some(asking)
}

impl WorkspaceSession {
    fn server_of(&self, asking: &OnScreen, stop: &StopSwitch) -> Result<Server, SendProblem> {
        let mut urls = Vec::new();
        for (now, random) in &two_fixed_moments() {
            let around = Around {
                scripts: self,
                stop,
                now: *now,
                random: Some(random),
            };
            urls.push(self.prepare_to_send(asking, around)?.order.url);
        }
        Ok(Server {
            branch: asking.head.branch.clone(),
            url: ContentHash::of(urls.join("\n").as_bytes()),
        })
    }

    fn read_schema(&self, answer: &Answer, used: &[SecretValue]) -> Result<Schema, SchemaProblem> {
        let is_too_large = answer.is_body_cut || answer.body.len() > MOST_SCHEMA_BYTES;
        let schema = if is_too_large {
            Err(UnreadableSchema::TooLarge)
        } else {
            Schema::of_the_answer(&answer.body)
        };
        schema.map_err(|why| {
            let why = match why {
                UnreadableSchema::Refused(said) => {
                    let said = self.hide_used(&said, used);
                    let said = said.as_str().chars().take(MOST_MESSAGE_CHARS);
                    UnreadableSchema::Refused(said.collect())
                }
                why => why,
            };
            SchemaProblem::Unreadable {
                status: answer.status,
                why,
            }
        })
    }

    pub fn load_schema(
        &self,
        ports: &SendPorts,
        path: &DocPath,
        actor: &Actor,
        consent: &dyn Consent,
        stop: &StopSwitch,
    ) -> Result<LoadedSchema, SchemaProblem> {
        let on_screen = self.state().on_screen(path)?;
        let asking =
            introspecting(&on_screen).ok_or_else(|| SchemaProblem::NotGraphQl(path.clone()))?;
        let mut prepared = self.prepare_to_send(&asking, self.around(Some(ports), stop))?;
        let server = self.server_of(&asking, stop)?;
        let jar = self.cookie_jar();
        if prepared.uses_cookies {
            add_cookies(&jar, &mut prepared)?;
        }
        let gate = Gate::new(self, consent, actor, server.branch.clone());
        let asked_by = AskedBy {
            path,
            moves_seen: on_screen.moves_seen,
        };
        let signing = Signing {
            ports,
            gate: &gate,
            asked_by,
            reached: None,
            stop,
        };
        let mut used = prepared.secrets.clone();
        used.extend(self.sign_when_agreed(&signing, &mut prepared)?);
        let not_answered = |error| SendProblem::NotAnswered {
            branch: server.branch.clone(),
            error,
        };
        if stop.is_stopped() {
            return Err(not_answered(SendError::Stopped).into());
        }
        let traced = Traced::new(self, RequestOrigin::Schema, asked_by, used.clone());
        let answer = traced.send(ports.sender.as_ref(), &prepared.order, stop);
        self.work_on_private_files(|notices| self.learn_from(&jar, notices));
        let answer = answer.map_err(not_answered)?;
        let loaded = LoadedSchema {
            at: self.app.clock.now(),
            schema: Arc::new(self.read_schema(&answer, &used)?),
        };
        lock(&self.schemas.0).insert(server, loaded.clone());
        Ok(loaded)
    }

    pub(super) fn schema_of(&self, on_screen: &OnScreen) -> Option<LoadedSchema> {
        if lock(&self.schemas.0).is_empty() {
            return None;
        }
        let asking = introspecting(on_screen)?;
        let stop = StopSwitch::default();
        let server = self.server_of(&asking, &stop).ok()?;
        lock(&self.schemas.0).get(&server).cloned()
    }
}
